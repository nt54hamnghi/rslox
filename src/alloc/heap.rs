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

use super::string::Str;

const HEAP_SIZE: usize = 4 * 1024 * 1024;

#[derive(Debug)]
pub struct Heap {
    space: Box<[u8]>,
    top: usize,
}

impl Heap {
    pub fn new() -> Self {
        Self {
            space: vec![0; HEAP_SIZE].into_boxed_slice(),
            top: 0,
        }
    }

    pub fn alloc_str(&mut self, s: String) -> Str {
        let end = self.top + s.len();

        if end > self.space.len() {
            panic!("cannot allocate string: heap is full")
        }

        let dst = &mut self.space[self.top..end];
        dst.copy_from_slice(s.as_bytes());
        self.top = end;

        // SAFETY:
        // `dst` contains valid UTF-8 since we copied the entire byte
        // sequence of a valid `String` into it.
        let s = unsafe { std::str::from_utf8_unchecked(&dst) };
        Str::from_heap_parts(s)
    }
}
