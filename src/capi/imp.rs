// src/capi/imp.rs
//
// C handles and Rust type conversions
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! # Ownership and lifetimes
//!
//! A reader or writer block owns, and drops in this order: the Rust
//! reader or writer, the `Grammars` (the grammar set attached to string
//! tables), then its private `GlobalStrings` when the config gave none,
//! and finally its reference to the grammar set. The Rust types borrow
//! each other with lifetimes; inside the block those lifetimes
//! are erased to `'static`. That is sound because every borrowed part
//! lives in its own heap allocation that the block creates, never
//! moves, and frees only after everything borrowing it has been
//! dropped. The parts are held as raw pointers (not `Box`) so that
//! moving the block never asserts uniqueness over memory that is
//! borrowed.

use std::boxed::Box;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::ErrorKind;
use crate::grammar::{GrammarSet, Grammars};
use crate::strings::{GlobalConfig, GlobalStrings};

mod config;
mod events;
mod reader;
mod writer;

pub(super) use config::*;
pub(super) use events::*;
pub(super) use reader::*;
pub(super) use writer::*;

pub(super) const MAGIC_STRINGS: u32 = 0x4558_4953; // "EXIS"
pub(super) const MAGIC_GRAMMARS: u32 = 0x4558_4947; // "EXIG"
pub(super) const MAGIC_READER: u32 = 0x4558_4952; // "EXIR"
pub(super) const MAGIC_WRITER: u32 = 0x4558_4957; // "EXIW"
const MAGIC_FREED: u32 = 0xDEAD_0000;

pub(super) fn status_of(kind: ErrorKind) -> exi_status {
    match kind {
        ErrorKind::Arg => EXI_E_ARG,
        ErrorKind::State => EXI_E_STATE,
        ErrorKind::Io => EXI_E_IO,
        ErrorKind::Header => EXI_E_HEADER,
        ErrorKind::Grammar => EXI_E_GRAMMAR,
        ErrorKind::Value => EXI_E_VALUE,
        ErrorKind::Truncated => EXI_E_TRUNCATED,
        ErrorKind::Limit => EXI_E_LIMIT,
        ErrorKind::Schema => EXI_E_SCHEMA,
        ErrorKind::Unsupported => EXI_E_UNSUPPORTED,
        ErrorKind::Xml => EXI_E_XML,
        ErrorKind::BufferFull => EXI_E_BUFFER_FULL,
        ErrorKind::Unencodable => EXI_E_UNENCODABLE,
        ErrorKind::NoMem => EXI_E_NOMEM,
        ErrorKind::Aborted => EXI_E_ABORTED,
        ErrorKind::Internal => EXI_E_INTERNAL,
    }
}

/// Runs `f`, turning a panic into `on_panic`.
pub(super) fn guard<T>(on_panic: T, f: impl FnOnce() -> T) -> T {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .unwrap_or(on_panic)
}

/// A C string view as `&str`; `None` when it is not UTF-8.
///
/// # Safety
///
/// `s.ptr` is valid for `s.len` bytes, or `s.len` is 0.
pub(super) unsafe fn str_of<'a>(s: exi_str) -> Option<&'a str> {
    if s.len == 0 {
        return Some("");
    }
    if s.ptr.is_null() {
        return None;
    }
    // SAFETY: the caller guarantees `ptr` is valid for `len` bytes.
    let bytes =
        unsafe { core::slice::from_raw_parts(s.ptr.cast::<u8>(), s.len) };
    core::str::from_utf8(bytes).ok()
}

/// A static message for a status.
pub(super) fn status_text(s: exi_status) -> &'static core::ffi::CStr {
    match s {
        EXI_OK => c"ok",
        EXI_END => c"end",
        EXI_NEED_INPUT => c"need input",
        EXI_E_ARG => c"invalid argument",
        EXI_E_STATE => c"call not valid in this state",
        EXI_E_NOMEM => c"out of memory",
        EXI_E_IO => c"input or output failed",
        EXI_E_HEADER => c"malformed EXI header",
        EXI_E_GRAMMAR => c"stream does not match the grammar",
        EXI_E_VALUE => c"malformed value",
        EXI_E_TRUNCATED => c"input ended inside an event",
        EXI_E_LIMIT => c"a limit was exceeded",
        EXI_E_SCHEMA => c"schema mismatch",
        EXI_E_UNSUPPORTED => c"not supported by this build",
        EXI_E_XML => c"XML is not well-formed",
        EXI_E_INTERNAL => c"internal error",
        EXI_E_ABORTED => c"stopped by a handler",
        EXI_E_BUFFER_FULL => c"output buffer full",
        EXI_E_UNENCODABLE => c"event fits no production",
        _ => c"unknown status",
    }
}

/// A reader or writer block: what an export does when its call panics.
pub(super) trait Block {
    fn poison(&mut self);
}

/// Copy a size-versioned config and allocate its reader or writer.
///
/// # Safety
///
/// `cfg` satisfies the corresponding constructor's pointer contract.
/// `build` accepts the copied config under that same contract.
pub(super) unsafe fn new_block<C: Config, B: Block>(
    cfg: *const C,
    build: unsafe fn(&C) -> Option<B>,
) -> *mut B {
    guard(core::ptr::null_mut(), || {
        // SAFETY: the caller guarantees the config and its pointers.
        let Some(c) = (unsafe { read_sized(cfg) }) else {
            return core::ptr::null_mut();
        };
        // SAFETY: the copied config preserves the caller's pointers.
        match unsafe { build(&c) } {
            Some(block) => Box::into_raw(Box::new(block)),
            None => core::ptr::null_mut(),
        }
    })
}

/// The reader behind a handle, or `None` for NULL or a wrong or freed
/// handle.
///
/// # Safety
///
/// `r` is NULL or a pointer from `exi_reader_new` not yet freed.
pub(super) unsafe fn reader<'a>(
    r: *mut exi_reader,
) -> Option<&'a mut ReaderObj> {
    // SAFETY: the caller guarantees the pointer.
    let o = unsafe { (r as *mut ReaderObj).as_mut() }?;
    (o.magic == MAGIC_READER).then_some(o)
}

/// # Safety
///
/// As [`reader`], for writers.
pub(super) unsafe fn writer<'a>(
    w: *mut exi_writer,
) -> Option<&'a mut WriterObj> {
    // SAFETY: the caller guarantees the pointer.
    let o = unsafe { (w as *mut WriterObj).as_mut() }?;
    (o.magic == MAGIC_WRITER).then_some(o)
}

/// Runs an export on a block: `EXI_E_ARG` without one; a panic poisons
/// the block and returns `EXI_E_INTERNAL`.
fn on_block<B: Block>(
    b: Option<&mut B>,
    f: impl FnOnce(&mut B) -> exi_status,
) -> exi_status {
    let Some(b) = b else { return EXI_E_ARG };
    let p: *mut B = b;
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(b)))
        .unwrap_or_else(|_| {
            // SAFETY: still live: only `_free` ends it.
            unsafe { (*p).poison() };
            EXI_E_INTERNAL
        })
}

pub(super) fn on_reader(
    r: *mut exi_reader,
    f: impl FnOnce(&mut ReaderObj) -> exi_status,
) -> exi_status {
    // SAFETY: the export's contract.
    guard(EXI_E_INTERNAL, || on_block(unsafe { reader(r) }, f))
}

pub(super) fn on_writer(
    w: *mut exi_writer,
    f: impl FnOnce(&mut WriterObj) -> exi_status,
) -> exi_status {
    // SAFETY: the export's contract.
    guard(EXI_E_INTERNAL, || on_block(unsafe { writer(w) }, f))
}

/// The grammar set behind a handle, or `None` for NULL or a wrong
/// handle.
///
/// # Safety
///
/// `g` is NULL or a live grammar set.
pub(super) unsafe fn grammar_set<'a>(
    g: *const exi_grammar_set,
) -> Option<&'a GrammarSetObj> {
    // SAFETY: the caller guarantees the pointer.
    let o = unsafe { (g as *const GrammarSetObj).as_ref() }?;
    (o.magic == MAGIC_GRAMMARS).then_some(o)
}

// ----- string tables and grammar sets -----

pub(super) struct StringsObj {
    pub magic: u32,
    pub strings: GlobalStrings,
}

pub(super) struct GrammarSetObj {
    pub magic: u32,
    pub refs: AtomicUsize,
    pub is_static: bool,
    pub set: GrammarSet,
}

// SAFETY: a GrammarSet is immutable and Send + Sync; the count is
// atomic.
unsafe impl Sync for GrammarSetObj {}

pub(super) fn schemaless() -> *mut GrammarSetObj {
    static SET: OnceLock<GrammarSetObj> = OnceLock::new();
    let g = SET.get_or_init(|| GrammarSetObj {
        magic: MAGIC_GRAMMARS,
        refs: AtomicUsize::new(1),
        is_static: true,
        set: GrammarSet::schemaless(),
    });
    g as *const GrammarSetObj as *mut GrammarSetObj
}

/// # Safety
///
/// `g` is a live grammar set.
pub(super) unsafe fn retain(g: *mut GrammarSetObj) {
    // SAFETY: the caller guarantees `g` is live.
    let r = unsafe { &*g };
    if !r.is_static {
        r.refs.fetch_add(1, Ordering::Relaxed);
    }
}

/// # Safety
///
/// `g` is a live grammar set the caller holds a reference to.
pub(super) unsafe fn release(g: *mut GrammarSetObj) {
    // SAFETY: the caller guarantees `g` is live.
    let r = unsafe { &*g };
    if r.is_static {
        return;
    }
    if r.refs.fetch_sub(1, Ordering::AcqRel) == 1 {
        // SAFETY: the last reference: nothing else uses it; it came
        // from Box::into_raw.
        drop(unsafe { Box::from_raw(g) });
    }
}

/// The parts a reader or writer block owns besides the Rust reader or
/// writer.
pub(super) struct Parts {
    /// From `Box::into_raw`, or borrowed from an `exi_strings` handle.
    strings: *mut GlobalStrings,
    owns_strings: bool,
    set: *mut GrammarSetObj,
    grammars: *mut Grammars<'static>,
}

impl Parts {
    /// # Safety
    ///
    /// `strings` is NULL or a live `exi_strings` handle; `set` is NULL
    /// or a live grammar set. Both outlive the block.
    pub unsafe fn new(
        strings: *mut exi_strings,
        set: *mut exi_grammar_set,
    ) -> Option<Parts> {
        let (strings, owns) = if strings.is_null() {
            (
                Box::into_raw(Box::new(
                    GlobalStrings::new(GlobalConfig::new()).ok()?,
                )),
                true,
            )
        } else {
            let s = strings as *mut StringsObj;
            // SAFETY: the caller guarantees a live handle.
            if unsafe { (*s).magic } != MAGIC_STRINGS {
                return None;
            }
            // SAFETY: as above.
            (unsafe { &mut (*s).strings } as *mut GlobalStrings, false)
        };
        let set = if set.is_null() {
            schemaless()
        } else {
            set as *mut GrammarSetObj
        };
        // SAFETY: the caller guarantees a live set; the static one is
        // always live.
        if unsafe { (*set).magic } != MAGIC_GRAMMARS {
            if owns {
                // SAFETY: created above.
                drop(unsafe { Box::from_raw(strings) });
            }
            return None;
        }
        // SAFETY: as above.
        unsafe { retain(set) };
        // SAFETY: both pointees live until `Drop for Parts` frees them,
        // after the reader or writer that borrows them (the block drops
        // that first).
        let (s_ref, g_ref): (&'static GlobalStrings, &'static GrammarSet) =
            unsafe { (&*strings, &(*set).set) };
        match g_ref.attach(s_ref) {
            Ok(g) => Some(Parts {
                strings,
                owns_strings: owns,
                set,
                grammars: Box::into_raw(Box::new(g)),
            }),
            Err(_) => {
                // SAFETY: undo what was done above.
                unsafe { release(set) };
                if owns {
                    // SAFETY: created above, and nothing borrows it.
                    drop(unsafe { Box::from_raw(strings) });
                }
                None
            }
        }
    }

    pub fn grammars(&self) -> &'static Grammars<'static> {
        // SAFETY: see the module documentation.
        unsafe { &*self.grammars }
    }
}

impl Drop for Parts {
    fn drop(&mut self) {
        // SAFETY: created in `new`; the reader or writer using them is
        // already dropped.
        unsafe {
            drop(Box::from_raw(self.grammars));
            if self.owns_strings {
                drop(Box::from_raw(self.strings));
            }
            release(self.set);
        }
    }
}
