use std::error;
use std::fmt;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Compile(#[source] color_eyre::Report),
    #[error("{0}")]
    Runtime(#[source] color_eyre::Report),
}

#[derive(Debug)]
pub struct Located<E> {
    inner: E,
    line: usize,
    site: Option<String>,
    note: Option<String>,
}

/// Displays the error with its source location and an optional note.
///
/// # Example
///
/// ```text
/// error: operands must be numbers
///  --> line 12 at '+'
///   |
///   = note: found string and number
/// ```
impl<E: fmt::Display> fmt::Display for Located<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "error: {}", self.inner)?;
        write!(f, " --> line {}", self.line)?;

        if let Some(site) = &self.site {
            write!(f, " at '{site}'")?;
        }

        if let Some(extra) = &self.note {
            write!(f, "\n  |\n  = note: {extra}")?;
        }

        Ok(())
    }
}

impl<E> Located<E> {
    fn new(inner: E, line: usize) -> Self {
        Self {
            inner,
            line,
            site: None,
            note: None,
        }
    }

    /// Returns a reference to the inner error.
    pub fn inner(&self) -> &E {
        &self.inner
    }

    /// Consumes `self` and returns the inner error.
    pub fn into_inner(self) -> E {
        self.inner
    }

    /// Returns the source line associated with this error.
    pub fn line(&self) -> usize {
        self.line
    }

    /// Returns the source site associated with this error, if any.
    pub fn site(&self) -> Option<&str> {
        self.site.as_deref()
    }

    /// Returns the note associated with this error, if any.
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// Sets the source site associated with this error.
    pub fn at(mut self, site: impl Into<String>) -> Self {
        self.site = Some(site.into());
        self
    }

    /// Adds a note to display alongside this error.
    pub fn with(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }

    /// Maps the inner error while preserving its source location and optional annotations.
    pub fn map_error<F>(self, map: impl FnOnce(E) -> F) -> Located<F>
    where
        F: error::Error,
    {
        Located {
            inner: map(self.inner),
            line: self.line,
            site: self.site,
            note: self.note,
        }
    }
}

pub trait LocationContext: error::Error + Sized {
    fn on(self, line: usize) -> Located<Self> {
        Located::new(self, line)
    }
}

impl<E: error::Error> LocationContext for E {}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct StringError(String);

impl StringError {
    pub fn new(msg: impl Into<String>) -> Self {
        Self(msg.into())
    }
}

macro_rules! located {
    ($msg:literal, $line:expr) => {
        $crate::errors::located!(format!($msg), $line)
    };
    ($msg:expr, $line:expr) => {{
        use $crate::errors::LocationContext as _;

        let line = Into::<usize>::into($line);
        $crate::errors::StringError::new($msg).on(line)
    }};
}

pub(crate) use located;

impl<E> From<Located<E>> for color_eyre::Report
where
    E: error::Error + Send + Sync + 'static,
{
    fn from(value: Located<E>) -> Self {
        Self::new(LocatedError(value))
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
struct LocatedError<E>(Located<E>);

#[cfg(test)]
#[track_caller]
pub(crate) fn assert_located<E>(report: color_eyre::Report, line: usize, msg: &str)
where
    E: error::Error + Send + Sync + 'static,
{
    let LocatedError(err) = report.downcast::<LocatedError<E>>().unwrap();

    assert_eq!(err.line(), line);
    assert_eq!(err.into_inner().to_string(), msg);
}

#[derive(Debug)]
pub struct ErrorGroup(Vec<color_eyre::Report>);

impl ErrorGroup {
    pub fn new() -> Self {
        Self(Vec::new())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &color_eyre::Report> {
        self.0.iter()
    }

    pub fn push(&mut self, err: impl Into<color_eyre::Report>) {
        self.0.push(err.into());
    }

    pub fn extend<T, E>(&mut self, iter: T)
    where
        E: Into<color_eyre::Report>,
        T: IntoIterator<Item = E>,
    {
        let errs = iter.into_iter().map(Into::into);
        self.0.extend(errs);
    }

    pub fn into_report(self) -> color_eyre::Report {
        #[derive(Debug, thiserror::Error)]
        #[error("{0}")]
        struct Inner(ErrorGroup);

        Inner(self).into()
    }
}

impl IntoIterator for ErrorGroup {
    type Item = color_eyre::Report;
    type IntoIter = std::vec::IntoIter<Self::Item>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}

impl fmt::Display for ErrorGroup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, err) in self.iter().enumerate() {
            if i > 0 {
                writeln!(f)?;
            }
            write!(f, "{err}")?;
        }
        Ok(())
    }
}

impl From<color_eyre::Report> for ErrorGroup {
    fn from(err: color_eyre::Report) -> Self {
        Self(vec![err])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use rstest::rstest;

    impl ErrorGroup {
        fn messages(&self) -> Vec<String> {
            self.iter().map(ToString::to_string).collect()
        }
    }

    #[test]
    fn new_error_group_is_empty() {
        let group = ErrorGroup::new();
        assert!(group.is_empty());
    }

    #[test]
    fn push_preserves_insertion_order() {
        let mut group = ErrorGroup::new();
        group.push(StringError::new("first"));
        group.push(StringError::new("second"));

        assert!(!group.is_empty());
        assert_eq!(group.messages(), ["first", "second"]);
    }

    #[test]
    fn extend_appends_errors_from_another_group() {
        let mut group = ErrorGroup::new();
        group.push(StringError::new("first"));

        let mut other = ErrorGroup::new();
        other.push(StringError::new("second"));
        other.push(StringError::new("third"));
        group.extend(other);

        assert_eq!(group.messages(), ["first", "second", "third"]);
    }

    #[rstest]
    #[case::empty(&[], "")]
    #[case::single(&["first"], "first")]
    #[case::multiple(&["first", "second", "third"], "first\nsecond\nthird")]
    fn display_error_group(#[case] messages: &[&str], #[case] expected: &str) {
        let mut group = ErrorGroup::new();
        group.extend(messages.iter().copied().map(StringError::new));

        assert_eq!(group.to_string(), expected);
    }

    #[test]
    fn into_report_preserves_display() {
        let mut group = ErrorGroup::new();
        group.push(StringError::new("first"));
        group.push(StringError::new("second"));
        let expected = group.to_string();

        let report = group.into_report();
        assert_eq!(report.to_string(), expected);
    }
}
