//! Use [`intern_str`] for string literals and
//! [`Heap::alloc_str`](super::heap::Heap::alloc_str) for strings created at
//! runtime. Both return a [`Str`]. Two handles compare equal if their contents
//! match, regardless of how they were created.
//!
//! A heap-allocated string and any slices borrowed from it must only be used while
//! its heap is alive.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fmt::Display;
use std::hash::Hash;

thread_local! {
    static INTERNER: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

/// Interns `s` and returns a handle to its string value.
pub fn intern_str(s: impl Into<String>) -> Str {
    let s = s.into();
    INTERNER.with_borrow_mut(|table| {
        let stored = match table.get(&s) {
            Some(stored) => stored,
            None => {
                table.insert(s.clone());
                table.get(&s).unwrap()
            }
        };
        Str::from_interned(stored)
    })
}

/// A lightweight, copyable handle to an immutable string.
///
/// Copying a `Str` copies only the handle, not the string's contents.
/// Use [`Str::as_str`] to access the contents as a string slice and
/// [`Str::len`] to obtain the length in bytes.
#[derive(Debug, Clone, Copy)]
pub struct Str(Repr);

/// Identifies the source of a string handle's contents.
#[derive(Debug, Clone, Copy)]
enum Repr {
    /// A string shared through interning.
    Interned(*const str),
    /// A string managed by the runtime heap.
    Heap(*const str),
}

impl Str {
    pub(super) fn from_interned(s: &str) -> Self {
        Self(Repr::Interned(s as *const str))
    }

    pub(super) fn from_heap_parts(s: &str) -> Self {
        Self(Repr::Heap(s as *const str))
    }

    pub fn as_str(&self) -> &str {
        match self.0 {
            Repr::Interned(ptr) => {
                // SAFETY:
                // The pointer points to a valid `str` since it's derived from a `&str`
                // passed to `Str::from_interned` and is stored in a private field.
                // This also implies that the pointer is non-null and properly aligned.
                //
                // It's also dereferenceable because it points directly to the memory
                // buffer of the interned `String`, and our access stays within the
                // bounds of that allocation. The `String` is stored in a thread-local
                // `HashSet` and stays alive until the thread terminates. Even if the
                // `HashSet` resizes and moves the `String` structs, their heap buffers
                // remain in place.
                //
                // Runtime string values are immutable, so we never hand out mutable
                // references to them. All references are therefore shared.

                unsafe { &*ptr }
            }
            Repr::Heap(ptr) => {
                // SAFETY:
                // The pointer points to a valid `str` since it's derived from a `&str`
                // passed to `Str::from_heap_parts` and is stored in a private field.
                // This also implies that the pointer is non-null and properly aligned.
                //
                // It's also dereferenceable because it points directly into the byte
                // buffer of our managed `Heap`, and our access stays within the bounds
                // of that allocation. The buffer is backed by a `Box`, so it remains
                // in place even if the `Heap` itself moves.
                //
                // The buffer stays alive until the `Heap` is dropped, which only
                // happens once the interpreter finishes execution, at which point
                // we no longer need these strings.
                //
                // Runtime string values are immutable, so we never hand out mutable
                // references to them. All references are therefore shared.
                unsafe { &*ptr }
            }
        }
    }

    pub fn len(&self) -> usize {
        match self.0 {
            Repr::Interned(ptr) => (ptr as *const [u8]).len(),
            Repr::Heap(ptr) => (ptr as *const [u8]).len(),
        }
    }
}

impl PartialEq for Str {
    fn eq(&self, other: &Self) -> bool {
        use self::Repr::*;
        if let (Interned(l), Interned(r)) = (self.0, other.0) {
            return std::ptr::eq(l, r);
        }
        self.as_str() == other.as_str()
    }
}

impl Eq for Str {}

impl Hash for Str {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        let s = self.as_str();
        s.hash(state);
    }
}

impl AsRef<str> for Str {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl Display for Str {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        Display::fmt(self.as_str(), f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloc::intern_str;

    use rstest::rstest;

    #[rstest]
    #[case::empty("")]
    #[case::ascii("lox")]
    #[case::utf8("café")]
    fn as_str(#[case] s: &str) {
        let interned = intern_str(s);
        let heap = Str::from_heap_parts(s);

        assert_eq!(interned.as_str(), s);
        assert_eq!(heap.as_str(), s);
    }

    #[rstest]
    #[case::empty("", 0)]
    #[case::ascii("lox", 3)]
    #[case::utf8("café", 5)]
    fn len_in_bytes(#[case] s: &str, #[case] expected: usize) {
        let interned = intern_str(s);
        let heap = Str::from_heap_parts(s);

        assert_eq!(interned.len(), expected);
        assert_eq!(heap.len(), expected);
    }

    #[rstest]
    #[case::equal("lox", "lox", true)]
    #[case::different("lox", "fox", false)]
    #[case::prefix("lo", "lox", false)]
    fn interned_string_equality(#[case] lhs: &str, #[case] rhs: &str, #[case] expected: bool) {
        let lhs = intern_str(lhs);
        let rhs = intern_str(rhs);

        assert_eq!(lhs == rhs, expected);
    }

    #[rstest]
    #[case::equal("lox", "lox", true)]
    #[case::different("lox", "fox", false)]
    #[case::prefix("lo", "lox", false)]
    fn heap_string_equality(#[case] lhs: String, #[case] rhs: String, #[case] expected: bool) {
        let lhs = Str::from_heap_parts(&lhs);
        let rhs = Str::from_heap_parts(&rhs);

        assert_eq!(lhs == rhs, expected);
    }

    #[rstest]
    #[case::equal("lox", "lox", true)]
    #[case::different("lox", "fox", false)]
    #[case::prefix("lo", "lox", false)]
    fn mixed_string_equality(#[case] lhs: &str, #[case] rhs: &str, #[case] expected: bool) {
        let interned = intern_str(lhs);
        let heap = Str::from_heap_parts(rhs);

        assert_eq!(interned == heap, expected);
        assert_eq!(heap == interned, expected);
    }

    #[rstest]
    #[case::empty("")]
    #[case::ascii("lox")]
    #[case::utf8("café")]
    fn equal_strings_hash_identically(#[case] s: &str) {
        use std::hash::{BuildHasher, RandomState};

        let interned = intern_str(s);
        let heap = Str::from_heap_parts(s);
        let hasher = RandomState::new();

        assert_eq!(hasher.hash_one(interned), hasher.hash_one(heap));
    }
}
