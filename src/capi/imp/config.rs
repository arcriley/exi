// src/capi/imp/config.rs
//
// Reading size-versioned C configs and converting options and limits
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use crate::{Coding, Limits, Options, Preserve, SchemaId, Sequence};
use std::vec::Vec;

use super::*;

/// A config struct: it starts with `uint32_t size`, and all zero bytes
/// are a valid value of it.
///
/// # Safety
///
/// Only for `#[repr(C)]` structs whose first field is `size: u32` and
/// whose fields are integers, raw pointers or `Option`s of fn pointers
/// (no `bool`, references or `NonNull`).
pub(in crate::capi) unsafe trait Config: Copy {}

// SAFETY: each is such a struct (see `src/capi/mod.rs`).
unsafe impl Config for exi_options {}
unsafe impl Config for exi_limits {}
unsafe impl Config for exi_strings_config {}
unsafe impl Config for exi_reader_config {}
unsafe impl Config for exi_writer_config {}
unsafe impl Config for exi_handlers {}

/// Copies a config struct the caller compiled with `size` bytes into a
/// zeroed full one. `None` for NULL, and for a `size` too small to
/// hold the field itself: a struct whose `size` was never set.
///
/// # Safety
///
/// `p` is NULL or points to at least `size` readable bytes, where
/// `size` is its first `u32`.
pub(in crate::capi) unsafe fn read_sized<T: Config>(p: *const T) -> Option<T> {
    // SAFETY: the caller's contract.
    unsafe { read_optional(p) }.flatten()
}

/// As `read_sized`, for a config that may be NULL: `Some(None)` for
/// NULL (the defaults), `None` for a `size` never set.
///
/// # Safety
///
/// As `read_sized`.
pub(in crate::capi) unsafe fn read_optional<T: Config>(
    p: *const T,
) -> Option<Option<T>> {
    if p.is_null() {
        return Some(None);
    }
    // SAFETY: every config struct starts with `uint32_t size`.
    let size = unsafe { *(p as *const u32) } as usize;
    if size < core::mem::size_of::<u32>() {
        return None;
    }
    // SAFETY: `T: Config`, so all zero bytes are a valid `T`.
    let mut out: T = unsafe { core::mem::zeroed() };
    let n = size.min(core::mem::size_of::<T>());
    // SAFETY: `p` has `size` readable bytes; `out` has
    // `size_of::<T>()`.
    unsafe {
        core::ptr::copy_nonoverlapping(
            p as *const u8,
            &mut out as *mut T as *mut u8,
            n,
        )
    };
    Some(Some(out))
}

// ----- options and limits -----

pub(in crate::capi) fn default_options() -> exi_options {
    exi_options {
        size: core::mem::size_of::<exi_options>() as u32,
        coding: EXI_CODING_BIT_PACKED,
        flags: 0,
        preserve: 0,
        block_size: 1_000_000,
        value_max_length: EXI_ABSENT,
        value_partition_capacity: EXI_ABSENT,
        schema_id_kind: EXI_SCHEMA_ID_ABSENT,
        _pad: 0,
        schema_id: exi_str { ptr: core::ptr::null(), len: 0 },
    }
}

/// # Safety
///
/// The schema id string of `o` is valid.
pub(in crate::capi) unsafe fn options_from(
    o: &exi_options,
) -> core::result::Result<Options, &'static core::ffi::CStr> {
    let coding = match o.coding {
        EXI_CODING_BIT_PACKED => Coding::BitPacked,
        EXI_CODING_BYTE_ALIGNED => Coding::ByteAligned,
        EXI_CODING_PRE_COMPRESSION => Coding::PreCompression,
        EXI_CODING_COMPRESSION => Coding::Compression,
        _ => return Err(c"unknown coding constant"),
    };
    if o.flags & !(EXI_OPT_STRICT | EXI_OPT_FRAGMENT | EXI_OPT_SELF_CONTAINED)
        != 0
        || o.preserve & !0x1F != 0
    {
        return Err(c"unknown flag bits");
    }
    let mut p = Preserve::empty();
    for (bit, f) in [
        (EXI_PRESERVE_DTD, Preserve::DTD),
        (EXI_PRESERVE_PREFIXES, Preserve::PREFIXES),
        (EXI_PRESERVE_LEXICAL, Preserve::LEXICAL_VALUES),
        (EXI_PRESERVE_COMMENTS, Preserve::COMMENTS),
        (EXI_PRESERVE_PIS, Preserve::PIS),
    ] {
        if o.preserve & bit != 0 {
            p |= f;
        }
    }
    let opt_u32 = |v: u64| -> core::result::Result<
        Option<u32>,
        &'static core::ffi::CStr,
    > {
        match v {
            EXI_ABSENT => Ok(None),
            v => u32::try_from(v)
                .map(Some)
                .map_err(|_| c"a value beyond unsignedInt"),
        }
    };
    let block = match o.block_size {
        0 => 1_000_000,
        v => u32::try_from(v).map_err(|_| c"blockSize beyond unsignedInt")?,
    };
    let schema_id = match o.schema_id_kind {
        EXI_SCHEMA_ID_ABSENT => SchemaId::Absent,
        EXI_SCHEMA_ID_NIL => SchemaId::Nil,
        EXI_SCHEMA_ID_BUILTIN => SchemaId::BuiltinTypes,
        EXI_SCHEMA_ID_VALUE => {
            // SAFETY: the caller guarantees the string.
            let s = unsafe { str_of(o.schema_id) }
                .ok_or(c"schemaId is not UTF-8")?;
            if s.is_empty() {
                SchemaId::BuiltinTypes
            } else {
                SchemaId::Id(s.into())
            }
        }
        _ => return Err(c"unknown schemaId kind"),
    };
    Options::builder()
        .coding(coding)
        .strict(o.flags & EXI_OPT_STRICT != 0)
        .fragment(o.flags & EXI_OPT_FRAGMENT != 0)
        .self_contained(o.flags & EXI_OPT_SELF_CONTAINED != 0)
        .preserve(p)
        .block_size(block)
        .value_max_length(opt_u32(o.value_max_length)?)
        .value_partition_capacity(opt_u32(o.value_partition_capacity)?)
        .schema_id(schema_id)
        .build()
        .map_err(|_| c"options that cannot be combined: strict with preserved DTDs, prefixes, comments, PIs or selfContained; selfContained with compression; or blockSize 0")
}

/// The C form of `o`; the schema id text, NUL-terminated, is kept in
/// `keep`.
pub(in crate::capi) fn options_to(
    o: &Options,
    keep: &mut Vec<Box<[u8]>>,
) -> exi_options {
    let mut c = default_options();
    c.coding = match o.coding() {
        Coding::BitPacked => EXI_CODING_BIT_PACKED,
        Coding::ByteAligned => EXI_CODING_BYTE_ALIGNED,
        Coding::PreCompression => EXI_CODING_PRE_COMPRESSION,
        Coding::Compression => EXI_CODING_COMPRESSION,
    };
    c.flags = (o.strict() as u32 * EXI_OPT_STRICT)
        | (o.fragment() as u32 * EXI_OPT_FRAGMENT)
        | (o.self_contained() as u32 * EXI_OPT_SELF_CONTAINED);
    c.preserve = o.preserve().bits() as u32;
    c.block_size = o.block_size() as u64;
    c.value_max_length = o.value_max_length().map_or(EXI_ABSENT, |v| v as u64);
    c.value_partition_capacity =
        o.value_partition_capacity().map_or(EXI_ABSENT, |v| v as u64);
    match o.schema_id() {
        SchemaId::Absent => c.schema_id_kind = EXI_SCHEMA_ID_ABSENT,
        SchemaId::Nil => c.schema_id_kind = EXI_SCHEMA_ID_NIL,
        SchemaId::BuiltinTypes => c.schema_id_kind = EXI_SCHEMA_ID_BUILTIN,
        SchemaId::Id(s) => {
            c.schema_id_kind = EXI_SCHEMA_ID_VALUE;
            let mut b = Vec::with_capacity(s.len() + 1);
            b.extend_from_slice(s.as_bytes());
            b.push(0);
            let b = b.into_boxed_slice();
            c.schema_id = exi_str { ptr: b.as_ptr().cast(), len: s.len() };
            keep.push(b);
        }
    }
    c
}

pub(in crate::capi) fn default_limits() -> exi_limits {
    let l = Limits::new();
    exi_limits {
        size: core::mem::size_of::<exi_limits>() as u32,
        max_depth: l.get_max_depth(),
        max_attributes: l.get_max_attributes(),
        max_integer_octets: l.get_max_integer_octets(),
        max_names: l.get_max_names(),
        max_list_items: l.get_max_list_items(),
        max_options_bytes: l.get_max_options_bytes(),
        max_entity_depth: l.get_max_entity_depth(),
        max_value_chars: l.get_max_value_chars(),
        max_binary_bytes: l.get_max_binary_bytes(),
        max_string_table_bytes: l.get_max_string_table_bytes(),
        max_learned_productions: l.get_max_learned_productions(),
        max_expanded_bytes: l.get_max_expanded_bytes(),
    }
}

pub(super) fn sequence_from(sequence: u32) -> Option<Sequence> {
    match sequence {
        EXI_SEQ_SINGLE => Some(Sequence::Single),
        EXI_SEQ_STREAMS => Some(Sequence::Streams),
        EXI_SEQ_FRAMES => Some(Sequence::Frames),
        _ => None,
    }
}

/// # Safety
///
/// As `read_optional` for the limits pointer.
pub(super) unsafe fn read_limits(p: *const exi_limits) -> Option<Limits> {
    // SAFETY: the caller guarantees NULL or a readable config.
    Some(
        unsafe { read_optional(p) }?
            .map_or_else(Limits::new, |l| limits_from(&l)),
    )
}

/// Zero fields mean the default.
fn limits_from(c: &exi_limits) -> Limits {
    let mut l = Limits::new();
    macro_rules! set {
        ($($f:ident),*) => { $( if c.$f != 0 { l = l.$f(c.$f); } )* };
    }
    set!(
        max_depth,
        max_attributes,
        max_integer_octets,
        max_names,
        max_list_items,
        max_options_bytes,
        max_entity_depth,
        max_value_chars,
        max_binary_bytes,
        max_string_table_bytes,
        max_learned_productions,
        max_expanded_bytes
    );
    l
}
