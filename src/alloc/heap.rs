//! This module provides a managed heap for dynamically allocated
//! runtime data.
//!
//! Strings are handled separately by interning them. The `Str` type
//! is a handle to an interned string and can only be created through
//! one of two allocation functions:
//!
//! - `alloc_str`: A module-level function that does not require a
//!   heap instance, intended for use by the compiler.
//! - `Heap::alloc_str`: An instance method intended for use by the VM.
//!
//! Both functions share the same thread-local string table. Since
//! compilation and execution occur sequentially, the compiler and
//! the VM never access the table concurrently.

use std::cell::RefCell;
use std::collections::HashSet;
use std::thread::LocalKey;

use string::Str;

thread_local! {
    static STRINGS: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

type StringTable = LocalKey<RefCell<HashSet<String>>>;

pub fn alloc_str(s: impl Into<String>) -> Str {
    intern_str(&STRINGS, s)
}

fn intern_str(strings: &'static StringTable, s: impl Into<String>) -> Str {
    let s = s.into();
    strings.with_borrow_mut(|table| {
        let stored = match table.get(&s) {
            Some(stored) => stored,
            None => {
                table.insert(s.clone());
                table.get(&s).unwrap()
            }
        };
        Str::new(stored)
    })
}

#[derive(Debug)]
pub struct Heap {
    strings: &'static StringTable,
}

impl Heap {
    pub fn new() -> Self {
        Self { strings: &STRINGS }
    }

    pub fn alloc_str(&mut self, s: impl Into<String>) -> Str {
        intern_str(self.strings, s)
    }
}

pub mod string {
    use std::fmt::Display;

    /// A copyable handle to a string stored in the interned string table.
    ///
    /// An `Str` instance can only be created through the `alloc_str`
    /// functions in the heap module, which intern the given string slice
    /// in the managed heap.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Str {
        ptr: *const str,
    }

    impl Str {
        pub(super) fn new(s: &str) -> Self {
            Self {
                ptr: s as *const str,
            }
        }

        pub fn as_str(&self) -> &str {
            // SAFETY:
            // The pointer points to a valid `str` since it's derived from a `&str`
            // passed to `Str::new` and is stored in a private field. This also
            // implies that the pointer is non-null and properly aligned.

            // It's also dereferenceable because it points directly to the heap
            // buffer of the interned `String`, and our access stays within the
            // bounds of that allocation. The `String` is stored in a thread-local
            // `HashSet` and stays alive until the thread terminates. Even if the
            // `HashSet` resizes and moves the `String` structs, their heap buffers
            // remain in place.

            // Runtime string values are immutable, so we never hand out mutable
            // references to them. All references are therefore shared.
            unsafe { &*self.ptr }
        }

        pub fn len(&self) -> usize {
            (self.ptr as *const [u8]).len()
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
}
