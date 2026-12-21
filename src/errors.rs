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
