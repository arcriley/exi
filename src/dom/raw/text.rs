// src/dom/raw/text.rs
//
// Text in C form
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Text that ends with a NUL.

use super::*;

/// A heap byte buffer that the tree points into (`name`, `content`,
/// `href`). It is owned through a raw pointer, not a `Box`: moving a
/// `Box` asserts unique access to its bytes, which would invalidate the
/// tree's pointers into them every time the buffer moved into a payload
/// or struct.
pub(crate) struct CBuf(ptr::NonNull<[u8]>);

impl CBuf {
    pub fn as_ptr(&self) -> *const u8 {
        self.0.as_ptr().cast()
    }
}

impl core::ops::Deref for CBuf {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY: the buffer is ours and alive until `drop`.
        unsafe { self.0.as_ref() }
    }
}

impl Drop for CBuf {
    fn drop(&mut self) {
        // SAFETY: made from `Box::into_raw` in `cstr`, freed once here.
        drop(unsafe { Box::from_raw(self.0.as_ptr()) });
    }
}

/// A NUL-terminated copy of `s`.
pub(crate) fn cstr(s: &str) -> CBuf {
    let mut v = alloc::vec::Vec::with_capacity(s.len() + 1);
    v.extend_from_slice(s.as_bytes());
    v.push(0);
    let b: Box<[u8]> = v.into_boxed_slice();
    // SAFETY: `Box::into_raw` is never null.
    CBuf(unsafe { ptr::NonNull::new_unchecked(Box::into_raw(b)) })
}

/// The text of a buffer made by [`cstr`].
pub(crate) fn text_of(b: &[u8]) -> &str {
    // SAFETY: every buffer passed here was made by `cstr` from a
    // `&str`, plus a NUL.
    unsafe { core::str::from_utf8_unchecked(&b[..b.len() - 1]) }
}

/// The NUL-terminated string at `p` (from a table or a `cstr` buffer).
///
/// # Safety
///
/// `p` points to valid UTF-8 ending in a NUL, alive for `'a`.
pub(crate) unsafe fn str_at<'a>(p: *const u8) -> &'a str {
    if p.is_null() {
        return "";
    }
    // SAFETY: the caller's contract.
    unsafe {
        let n = core::ffi::CStr::from_ptr(p.cast()).to_bytes();
        core::str::from_utf8_unchecked(n)
    }
}
