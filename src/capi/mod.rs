// src/capi/mod.rs
//
// C ABI for libexi (feature `capi`)
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! `include/exi.h` declares this module for C, written by hand;
//! `tests/c_api.rs` checks it against the code.
//! Names, numbers and layouts here are the ABI. Layer 2, the document
//! tree, is [`dom`], declared by the hand-written `include/exi_dom.h`.
//!
//! # Conventions
//!
//! | Rule | Detail |
//! |---|---|
//! | Status codes | `exi_status` (`int32_t`): `EXI_OK` 0, `EXI_END` 1, `EXI_NEED_INPUT` 2, negative codes one per `ErrorKind` (see [`crate::ErrorKind`]) |
//! | Strings | `exi_str { ptr, len }`, UTF-8. Strings libexi returns also have a NUL at `ptr[len]` that `len` does not count. Strings passed in need no NUL. An `exi_str` with `len` 0 may have a NULL `ptr` |
//! | Objects | opaque pointers. `_free(NULL)` is a no-op. Every handle starts with a magic tag; each call checks it and returns `EXI_E_ARG` (or NULL) for a wrong or freed handle |
//! | Config structs | start with `uint32_t size` = `sizeof` the struct the caller was compiled with. They only grow at the end; fields beyond `size` read as zero, and zero means the default. Constants are plain integers: an unknown value is `EXI_E_ARG` |
//! | Panics | every export catches panics and returns `EXI_E_INTERNAL` (or NULL); the object is poisoned. Callbacks are plain `extern "C"` and must not unwind |
//! | Poisoning | after a fatal error every call on the object except `_free` returns `EXI_E_STATE`. `EXI_E_UNENCODABLE` is not fatal |
//! | Threads | readers, writers and string tables: one thread at a time. Grammar sets are immutable and may be shared |
//! | Lifetimes | an `exi_strings` must outlive every reader and writer using it. Event payloads are valid until the next call on the same reader |
//!
//! # Readers and writers own their parts
//!
//! An `exi_reader` (likewise `exi_writer`) is one heap block holding,
//! in this drop order, the Rust reader, the grammar set attached to
//! string tables, and its private `GlobalStrings` when the config gave
//! none. Inside the block the Rust lifetimes are erased; that is sound
//! because the block is created and freed as a unit, and fields drop in
//! the order listed. Given an `exi_strings`, the block borrows it
//! instead.
//!
//! # Reader behaviour
//!
//! 1. Header options govern; `cfg->options` is used only when the
//!    header has none. With neither: `EXI_E_HEADER`.
//! 2. `exi_reader_feed` copies into the ring and stores the count taken
//!    in `*accepted`; the caller's buffer is free when the call
//!    returns. Flags apply once all `len` octets are taken.
//!    `exi_reader_buffer` returns free ring space; after reading into
//!    it, call `exi_reader_commit(r, n)`.
//! 3. With `EXI_FORMAT_XML` the reader parses XML text and returns the
//!    same events; `options` and `sequence` are ignored.
//! 4. `exi_reader_run` calls the handlers until the reader needs input
//!    or ends, and returns that status. A handler returning non-zero
//!    stops the run with `EXI_E_ABORTED` and poisons the reader.
//!
//! # Writer behaviour
//!
//! As [`crate::writer`]. With `write` NULL the writer accumulates its
//! output, and `exi_writer_take` returns it (valid until the next call)
//! and empties the buffer. With `EXI_FORMAT_XML` it writes XML text.

#![allow(non_camel_case_types)]

use core::ffi::{c_char, c_int, c_void};
use std::boxed::Box;

#[cfg(feature = "dom")]
pub mod dom;
mod grammars;
mod imp;
mod reader;
mod strings;
mod writer;

pub use grammars::*;
pub use reader::*;
pub use strings::*;
pub use writer::*;

use imp::*;

/// A status code.
pub type exi_status = i32;

pub const EXI_OK: exi_status = 0;
pub const EXI_END: exi_status = 1;
pub const EXI_NEED_INPUT: exi_status = 2;
pub const EXI_E_ARG: exi_status = -1;
pub const EXI_E_STATE: exi_status = -2;
pub const EXI_E_NOMEM: exi_status = -3;
pub const EXI_E_IO: exi_status = -4;
pub const EXI_E_HEADER: exi_status = -5;
pub const EXI_E_GRAMMAR: exi_status = -6;
pub const EXI_E_VALUE: exi_status = -7;
pub const EXI_E_TRUNCATED: exi_status = -8;
pub const EXI_E_LIMIT: exi_status = -9;
pub const EXI_E_SCHEMA: exi_status = -10;
pub const EXI_E_UNSUPPORTED: exi_status = -11;
pub const EXI_E_XML: exi_status = -12;
pub const EXI_E_INTERNAL: exi_status = -13;
pub const EXI_E_ABORTED: exi_status = -14;
pub const EXI_E_BUFFER_FULL: exi_status = -15;
pub const EXI_E_UNENCODABLE: exi_status = -16;

/// The ABI version: major in the high 16 bits, minor in the low 16.
pub const EXI_ABI_MAJOR: u32 = 0;
pub const EXI_ABI_MINOR: u32 = 13;

/// Feature bits from [`exi_features`].
pub const EXI_FEAT_XML_TEXT: u64 = 1 << 1;
pub const EXI_FEAT_SELF_CONTAINED: u64 = 1 << 4;
/// Bit-packed bodies (`EXI_CODING_BIT_PACKED`).
pub const EXI_FEAT_BIT_PACKED: u64 = 1 << 7;
/// Pre-compression and compression (`EXI_CODING_PRE_COMPRESSION`,
/// `EXI_CODING_COMPRESSION`).
pub const EXI_FEAT_DEFLATE: u64 = 1 << 0;
/// Layer 2, the document tree (`include/exi_dom.h`).
pub const EXI_FEAT_DOM: u64 = 1 << 8;

pub const EXI_NO_ID: u32 = u32::MAX;

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct exi_str {
    pub ptr: *const c_char,
    pub len: usize,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct exi_bytes {
    pub ptr: *const u8,
    pub len: usize,
}

/// A name. `uri_id`/`local_id` are the session numbers and
/// `global_uri`/`global_local` the global ids; `EXI_NO_ID` when
/// unknown.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct exi_name {
    pub uri: exi_str,
    pub local: exi_str,
    pub prefix: exi_str,
    pub uri_id: u32,
    pub local_id: u32,
    pub global_uri: u32,
    pub global_local: u32,
}

pub const EXI_V_NONE: u32 = 0;
pub const EXI_V_STRING: u32 = 1;
pub const EXI_V_BOOL: u32 = 2;
pub const EXI_V_INT: u32 = 3;
pub const EXI_V_DECIMAL: u32 = 4;
pub const EXI_V_FLOAT: u32 = 5;
pub const EXI_V_BINARY: u32 = 6;
pub const EXI_V_DATETIME: u32 = 7;
pub const EXI_V_QNAME: u32 = 8;
pub const EXI_V_LIST: u32 = 9;
pub const EXI_V_ENUM: u32 = 10;
/// `text` holds the value's digits: a `BigInt` or `BigDecimal`.
pub const EXI_VF_TEXT_ONLY: u32 = 1 << 0;
pub const EXI_VF_LEXICAL: u32 = 1 << 1;
pub const EXI_VF_UNTYPED: u32 = 1 << 2;
pub const EXI_VF_HEX: u32 = 1 << 3;
pub const EXI_VF_BOOL_DIGIT: u32 = 1 << 4;

pub const EXI_DATETIME_G_YEAR: u32 = 1;
pub const EXI_DATETIME_G_YEAR_MONTH: u32 = 2;
pub const EXI_DATETIME_DATE: u32 = 3;
pub const EXI_DATETIME_DATE_TIME: u32 = 4;
pub const EXI_DATETIME_G_MONTH: u32 = 5;
pub const EXI_DATETIME_G_MONTH_DAY: u32 = 6;
pub const EXI_DATETIME_G_DAY: u32 = 7;
pub const EXI_DATETIME_TIME: u32 = 8;

/// `kind` is an `EXI_DATETIME_*` constant.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct exi_datetime {
    pub kind: u32,
    pub tz_minutes: i32,
    pub year: i64,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub has_tz: u8,
    pub has_frac: u8,
    pub _pad: u8,
    pub frac_digits: u32,
    pub frac: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct exi_decimal {
    pub negative: u32,
    pub fraction_digits: u32,
    pub integral: u64,
    pub fraction: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct exi_float {
    pub mantissa: i64,
    pub exponent: i32,
    pub _pad: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct exi_list {
    pub items: *const exi_value,
    pub count: usize,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub union exi_value_u {
    pub boolean: i32,
    pub integer: i64,
    pub dec: exi_decimal,
    pub flt: exi_float,
    pub binary: exi_bytes,
    pub datetime: exi_datetime,
    pub qname: exi_name,
    pub list: exi_list,
    pub enum_ordinal: u32,
}

/// A value: `type` is an `EXI_V_*` constant and selects the union
/// member. `text` is always set for strings and enumerations, and for
/// any value when `EXI_VF_LEXICAL` is set.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct exi_value {
    pub r#type: u32,
    pub flags: u32,
    pub text: exi_str,
    pub u: exi_value_u,
}

pub const EXI_EV_SD: u32 = 1;
pub const EXI_EV_ED: u32 = 2;
pub const EXI_EV_SE: u32 = 3;
pub const EXI_EV_EE: u32 = 4;
pub const EXI_EV_AT: u32 = 5;
pub const EXI_EV_CH: u32 = 6;
pub const EXI_EV_NS: u32 = 7;
pub const EXI_EV_CM: u32 = 8;
pub const EXI_EV_PI: u32 = 9;
pub const EXI_EV_DT: u32 = 10;
pub const EXI_EV_ER: u32 = 11;
pub const EXI_EV_SC: u32 = 12;

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct exi_nsdecl {
    pub prefix: exi_str,
    pub uri: exi_str,
    pub local_element_ns: u32,
    pub _pad: u32,
}

/// One event. Only the fields listed for its type are set:
///
/// | Type | Fields |
/// |---|---|
/// | SE, EE | `name` |
/// | AT | `name`, `value` |
/// | CH | `value` |
/// | NS | `ns` (one entry) |
/// | CM | `value.text` |
/// | PI | `name.local` (target), `value.text` (data) |
/// | DT | `name.local`, `pubid`, `sysid`, `value.text` (internal subset) |
/// | ER | `name.local` |
#[repr(C)]
#[derive(Copy, Clone)]
pub struct exi_event {
    pub r#type: u32,
    pub depth: u32,
    pub name: exi_name,
    pub value: exi_value,
    pub pubid: exi_str,
    pub sysid: exi_str,
    pub ns: *const exi_nsdecl,
    pub ns_count: usize,
}

pub const EXI_CODING_BIT_PACKED: u32 = 0;
pub const EXI_CODING_BYTE_ALIGNED: u32 = 1;
pub const EXI_CODING_PRE_COMPRESSION: u32 = 2;
pub const EXI_CODING_COMPRESSION: u32 = 3;
pub const EXI_OPT_STRICT: u32 = 1 << 0;
pub const EXI_OPT_FRAGMENT: u32 = 1 << 1;
pub const EXI_OPT_SELF_CONTAINED: u32 = 1 << 2;
pub const EXI_PRESERVE_DTD: u32 = 1 << 0;
pub const EXI_PRESERVE_PREFIXES: u32 = 1 << 1;
pub const EXI_PRESERVE_LEXICAL: u32 = 1 << 2;
pub const EXI_PRESERVE_COMMENTS: u32 = 1 << 3;
pub const EXI_PRESERVE_PIS: u32 = 1 << 4;
pub const EXI_SCHEMA_ID_ABSENT: u32 = 0;
pub const EXI_SCHEMA_ID_NIL: u32 = 1;
pub const EXI_SCHEMA_ID_BUILTIN: u32 = 2;
pub const EXI_SCHEMA_ID_VALUE: u32 = 3;
/// "Not set" for the optional numeric options.
pub const EXI_ABSENT: u64 = u64::MAX;

/// Options. `exi_options_init` fills the EXI defaults.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct exi_options {
    pub size: u32,
    pub coding: u32,
    pub flags: u32,
    pub preserve: u32,
    pub block_size: u64,
    pub value_max_length: u64,
    pub value_partition_capacity: u64,
    pub schema_id_kind: u32,
    pub _pad: u32,
    pub schema_id: exi_str,
}

/// Limits; a zero field means the default.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct exi_limits {
    pub size: u32,
    pub max_depth: u32,
    pub max_attributes: u32,
    pub max_integer_octets: u32,
    pub max_names: u32,
    pub max_list_items: u32,
    pub max_options_bytes: u32,
    pub max_entity_depth: u32,
    pub max_value_chars: u64,
    pub max_binary_bytes: u64,
    pub max_string_table_bytes: u64,
    pub max_learned_productions: u64,
    pub max_expanded_bytes: u64,
}

/// Opaque: global string tables.
#[repr(C)]
pub struct exi_strings {
    _private: [u8; 0],
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct exi_strings_config {
    pub size: u32,
    /// 16 (0 = default) or 32.
    pub hash_bits: u32,
    /// 0 = 16 KiB.
    pub chunk_bytes: u32,
    pub _pad: u32,
    /// 0 = no limit.
    pub max_bytes: u64,
    pub max_strings: u64,
}

/// Opaque: a grammar set.
#[repr(C)]
pub struct exi_grammar_set {
    _private: [u8; 0],
}

/// Opaque: a reader.
#[repr(C)]
pub struct exi_reader {
    _private: [u8; 0],
}

/// Opaque: a writer.
#[repr(C)]
pub struct exi_writer {
    _private: [u8; 0],
}

pub const EXI_FORMAT_EXI: u32 = 0;
pub const EXI_FORMAT_XML: u32 = 1;
pub const EXI_SEQ_SINGLE: u32 = 0;
pub const EXI_SEQ_STREAMS: u32 = 1;
pub const EXI_SEQ_FRAMES: u32 = 2;
pub const EXI_RD_XML_DOCTYPE: u32 = 1 << 3;
pub const EXI_RD_XML_PREDEFINED_ONLY: u32 = 1 << 4;
pub const EXI_FEED_FINAL: u32 = 1 << 0;
pub const EXI_FEED_END_FRAME: u32 = 1 << 1;

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct exi_reader_config {
    pub size: u32,
    pub flags: u32,
    pub sequence: u32,
    pub format: u32,
    pub options: *const exi_options,
    /// NULL: schema-less.
    pub grammars: *mut exi_grammar_set,
    pub limits: *const exi_limits,
    /// NULL: private string tables.
    pub strings: *mut exi_strings,
    /// Ring size: 0 = 4096; otherwise 64, 256, 1024, 4096, 16384 or
    /// 65536.
    pub input_buffer_size: u32,
    pub _pad: u32,
}

/// Push callbacks; any may be NULL. Non-zero from a callback stops the
/// run.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct exi_handlers {
    pub size: u32,
    pub start_document: Option<extern "C" fn(user: *mut c_void) -> c_int>,
    pub end_document: Option<extern "C" fn(user: *mut c_void) -> c_int>,
    pub start_element: Option<
        extern "C" fn(user: *mut c_void, name: *const exi_name) -> c_int,
    >,
    pub end_element: Option<
        extern "C" fn(user: *mut c_void, name: *const exi_name) -> c_int,
    >,
    pub attribute: Option<
        extern "C" fn(
            user: *mut c_void,
            name: *const exi_name,
            value: *const exi_value,
        ) -> c_int,
    >,
    pub characters: Option<
        extern "C" fn(user: *mut c_void, value: *const exi_value) -> c_int,
    >,
    pub namespace_decl: Option<
        extern "C" fn(user: *mut c_void, ns: *const exi_nsdecl) -> c_int,
    >,
    pub comment:
        Option<extern "C" fn(user: *mut c_void, text: exi_str) -> c_int>,
    pub processing_instruction: Option<
        extern "C" fn(
            user: *mut c_void,
            target: exi_str,
            data: exi_str,
        ) -> c_int,
    >,
    pub doctype: Option<
        extern "C" fn(
            user: *mut c_void,
            name: exi_str,
            public_id: exi_str,
            system_id: exi_str,
            text: exi_str,
        ) -> c_int,
    >,
    pub entity_reference:
        Option<extern "C" fn(user: *mut c_void, name: exi_str) -> c_int>,
    pub self_contained: Option<extern "C" fn(user: *mut c_void) -> c_int>,
}

pub const EXI_HDR_COOKIE: u32 = 1 << 0;
pub const EXI_HDR_NO_OPTIONS: u32 = 1 << 1;
pub const EXI_WR_XML_DECLARATION: u32 = 1 << 3;
/// Canonical EXI (EXI C14N); refused with `EXI_HDR_COOKIE` and
/// `EXI_CODING_COMPRESSION`.
pub const EXI_WR_CANONICAL: u32 = 1 << 4;
/// With `EXI_WR_CANONICAL`: date-times in UTC (C14N `utcTime`).
pub const EXI_WR_UTC_TIME: u32 = 1 << 5;

/// Called with output octets; a status other than `EXI_OK` stops the
/// writer with that status.
pub type exi_write_fn = Option<
    extern "C" fn(
        user: *mut c_void,
        data: *const u8,
        len: usize,
    ) -> exi_status,
>;

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct exi_writer_config {
    pub size: u32,
    pub flags: u32,
    pub header: u32,
    pub sequence: u32,
    pub format: u32,
    pub _pad: u32,
    pub options: *const exi_options,
    pub grammars: *mut exi_grammar_set,
    /// NULL: accumulate; see `exi_writer_take`.
    pub write: exi_write_fn,
    pub write_user: *mut c_void,
    pub limits: *const exi_limits,
    pub strings: *mut exi_strings,
}

// ---------- general ----------

/// `(EXI_ABI_MAJOR << 16) | EXI_ABI_MINOR`.
///
/// ```
/// assert_eq!(exi::capi::exi_abi_version(), (exi::capi::EXI_ABI_MAJOR << 16) | exi::capi::EXI_ABI_MINOR);
/// ```
#[unsafe(no_mangle)]
pub extern "C" fn exi_abi_version() -> u32 {
    (EXI_ABI_MAJOR << 16) | EXI_ABI_MINOR
}

/// The crate version, NUL-terminated, static.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let v = core::ffi::CStr::from_ptr(exi_version_string()).to_str().unwrap();
///     assert_eq!(v, env!("CARGO_PKG_VERSION"));
/// }
/// ```
#[unsafe(no_mangle)]
pub extern "C" fn exi_version_string() -> *const c_char {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast()
}

/// The `EXI_FEAT_*` bits of this build: `EXI_FEAT_SELF_CONTAINED`
/// always, and one bit for each of the features `xml`, `dom`,
/// `bit-packed` and `compression`.
///
/// ```
/// use exi::capi::*;
/// let f = exi_features();
/// assert_ne!(f & EXI_FEAT_SELF_CONTAINED, 0);
/// assert_ne!(f & EXI_FEAT_DOM, 0);
/// assert_eq!(f & EXI_FEAT_BIT_PACKED != 0, cfg!(feature = "bit-packed"));
/// assert_eq!(f & EXI_FEAT_DEFLATE != 0, cfg!(feature = "compression"));
/// ```
#[unsafe(no_mangle)]
pub extern "C" fn exi_features() -> u64 {
    let on = |yes: bool, bit: u64| if yes { bit } else { 0 };
    EXI_FEAT_SELF_CONTAINED
        | on(cfg!(feature = "xml"), EXI_FEAT_XML_TEXT)
        | on(cfg!(feature = "dom"), EXI_FEAT_DOM)
        | on(cfg!(feature = "bit-packed"), EXI_FEAT_BIT_PACKED)
        | on(cfg!(feature = "compression"), EXI_FEAT_DEFLATE)
}

/// A static, NUL-terminated description of a status: `"ok"`, `"end"`,
/// `"need input"`, the `ErrorKind` in words for errors, `"unknown
/// status"` otherwise.
///
/// ```
/// use exi::capi::*;
/// use std::ffi::CStr;
/// let s = |c| unsafe { CStr::from_ptr(exi_status_string(c)) }.to_str().unwrap();
/// assert_eq!(s(EXI_OK), "ok");
/// assert_eq!(s(EXI_E_UNENCODABLE), "event fits no production");
/// assert_eq!(s(12345), "unknown status");
/// ```
#[unsafe(no_mangle)]
pub extern "C" fn exi_status_string(s: exi_status) -> *const c_char {
    status_text(s).as_ptr()
}

// ---------- options and limits ----------

/// Fills `*o` with EXI's defaults and sets `o->size`. NULL is a no-op.
///
/// # Safety
///
/// `o` is NULL or points to writable memory for an `exi_options`.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let mut o = core::mem::zeroed::<exi_options>();
///     exi_options_init(&mut o);
///     assert_eq!(o.size as usize, core::mem::size_of::<exi_options>());
///     assert_eq!((o.coding, o.flags, o.preserve), (EXI_CODING_BIT_PACKED, 0, 0));
///     assert_eq!(o.schema_id_kind, EXI_SCHEMA_ID_ABSENT);
///     exi_options_init(null_mut());                                // no-op
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_options_init(o: *mut exi_options) {
    if !o.is_null() {
        // SAFETY: the caller guarantees writable memory.
        unsafe { o.write(default_options()) };
    }
}

/// Checks a combination (see [`crate::options`]). On error, `*why`
/// (when not NULL) gets a static NUL-terminated reason.
///
/// # Safety
///
/// `o` points to an `exi_options`; `why` is NULL or writable.
///
/// ```
/// use exi::capi::*;
/// unsafe {
///     let mut o = core::mem::zeroed::<exi_options>();
///     exi_options_init(&mut o);
///     assert_eq!((o.coding, o.block_size, o.value_max_length), (EXI_CODING_BIT_PACKED, 1_000_000, EXI_ABSENT));
///     assert_eq!(exi_options_validate(&o, core::ptr::null_mut()), EXI_OK);
///     o.flags = EXI_OPT_STRICT;
///     o.preserve = EXI_PRESERVE_PREFIXES;
///     let mut why = core::ptr::null();
///     assert_eq!(exi_options_validate(&o, &mut why), EXI_E_ARG);
///     assert!(!why.is_null());
///     o.flags = 0; o.preserve = 0; o.coding = 9;                 // unknown constant
///     assert_eq!(exi_options_validate(&o, core::ptr::null_mut()), EXI_E_ARG);
///     let unset = core::mem::zeroed::<exi_options>();              // size never set
///     assert_eq!(exi_options_validate(&unset, core::ptr::null_mut()), EXI_E_ARG);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_options_validate(
    o: *const exi_options,
    why: *mut *const c_char,
) -> exi_status {
    guard(EXI_E_INTERNAL, || {
        // SAFETY: the caller guarantees the pointers.
        let Some(o) = (unsafe { read_sized(o) }) else { return EXI_E_ARG };
        // SAFETY: as above.
        match unsafe { options_from(&o) } {
            Ok(_) => EXI_OK,
            Err(reason) => {
                if !why.is_null() {
                    // SAFETY: the caller guarantees `why` is writable.
                    unsafe { why.write(reason.as_ptr()) };
                }
                EXI_E_ARG
            }
        }
    })
}

/// Fills `*l` with the default limits and sets `l->size`. NULL is a
/// no-op.
///
/// # Safety
///
/// `l` is NULL or writable.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let mut l = core::mem::zeroed::<exi_limits>();
///     exi_limits_init(&mut l);
///     assert_eq!(l.size as usize, core::mem::size_of::<exi_limits>());
///     assert_eq!(l.max_depth, exi::Limits::new().get_max_depth());
///     exi_limits_init(null_mut());                                 // no-op
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_limits_init(l: *mut exi_limits) {
    if !l.is_null() {
        // SAFETY: the caller guarantees writable memory.
        unsafe { l.write(default_limits()) };
    }
}
