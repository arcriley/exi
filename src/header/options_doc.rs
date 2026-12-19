// src/header/options_doc.rs
//
// The EXI options document
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

//! The grammar is in the header module documentation. Each element's
//! choice is its position among the productions of its state. In that
//! state `ee` is the position of EE.

use super::{S, header_err, unsupported};
use crate::coding::bits::BitDecoder;
use crate::coding::datatypes::{
    read_chars, read_uint, write_chars, write_uint,
};
use crate::coding::{Decoder, Encoder};
use crate::options::{Coding, Preserve, SchemaId};
use crate::{Error, ErrorKind, Limits, Options, Result};

/// Writes the code `pos` of a state with `n` productions.
fn code<E: Encoder>(e: &mut E, pos: u32, n: u32) -> Result<()> {
    e.nbit(S, pos, crate::coding::width(n))
}

pub(super) fn write<E: Encoder>(e: &mut E, o: &Options) -> Result<()> {
    let byte_or_pre =
        matches!(o.coding(), Coding::ByteAligned | Coding::PreCompression);
    let uncommon = byte_or_pre
        || o.self_contained()
        || o.value_max_length().is_some()
        || o.value_partition_capacity().is_some();
    let preserve = o.preserve() != Preserve::empty();
    // blockSize has an effect only with compression and
    // pre-compression, so it is sent only then (EXIficient does the
    // same).
    let block = o.block_size() != 1_000_000
        && matches!(o.coding(), Coding::Compression | Coding::PreCompression);
    let lesscommon = uncommon || preserve || block;
    let compression = o.coding() == Coding::Compression;
    let common =
        compression || o.fragment() || o.schema_id() != &SchemaId::Absent;

    code(e, 0, 2)?; // Doc: SE(header)
    // Header0..3: lesscommon, common, strict, EE
    let mut h = 0;
    if lesscommon {
        code(e, 0, 4)?;
        h = 1;
        let mut l = 0; // Less0..3: uncommon, preserve, blockSize, EE
        if uncommon {
            code(e, 0, 4)?;
            l = 1;
            // Unc0 has 7 productions (alignment …
            // datatypeRepresentationMap, SE(*), EE); Unc1..5 drop the
            // earlier SEs and SE(*).
            let unc_n = [7u32, 5, 4, 3, 2, 2];
            let unc_ee = [6u32, 4, 3, 2, 1, 1];
            let mut u = 0usize;
            let go = |e: &mut E, target: usize, u: &mut usize| -> Result<()> {
                // In Unc0, SE(alignment) is 0; in Unc_k the SE leading
                // to Unc_t is t - k - 1.
                code(e, (target - *u - 1) as u32, unc_n[*u])?;
                *u = target;
                Ok(())
            };
            if byte_or_pre {
                go(e, 1, &mut u)?;
                code(
                    e,
                    if o.coding() == Coding::ByteAligned { 0 } else { 1 },
                    2,
                )?; // Align0
                // byte / pre-compress: EE (0 bits); Align1: EE (0 bits)
            }
            if o.self_contained() {
                go(e, 2, &mut u)?; // selfContained: EE (0 bits)
            }
            if let Some(n) = o.value_max_length() {
                go(e, 3, &mut u)?;
                write_uint(e, S, n as u64)?; // UInt0: CH; UInt1: EE
            }
            if let Some(n) = o.value_partition_capacity() {
                go(e, 4, &mut u)?;
                write_uint(e, S, n as u64)?;
            }
            code(e, unc_ee[u], unc_n[u])?;
        }
        if preserve {
            code(e, 1 - l, 4 - l)?;
            l = 2;
            let flags = [
                Preserve::DTD,
                Preserve::PREFIXES,
                Preserve::LEXICAL_VALUES,
                Preserve::COMMENTS,
                Preserve::PIS,
            ];
            let mut at = 0usize; // flags before `at` are behind us
            for (i, f) in flags.iter().enumerate() {
                if o.preserve().contains(*f) {
                    code(e, (i - at) as u32, (6 - at) as u32)?; // flag element: EE (0 bits)
                    at = i + 1;
                }
            }
            code(e, (5 - at) as u32, (6 - at) as u32)?;
        }
        if block {
            code(e, 2 - l, 4 - l)?;
            l = 3;
            write_uint(e, S, o.block_size() as u64)?;
        }
        code(e, 3 - l, 4 - l)?;
    }
    if common {
        code(e, 1 - h, 4 - h)?;
        h = 2;
        let mut c = if compression {
            code(e, 0, 4)?;
            1
        } else {
            0
        };
        if o.fragment() {
            code(e, 1 - c, 4 - c)?;
            c = 2;
        }
        if !matches!(o.schema_id(), SchemaId::Absent) {
            code(e, 2 - c, 4 - c)?;
            c = 3;
        }
        match o.schema_id() {
            SchemaId::Nil => {
                code(e, 0, 2)?; // Sid0: AT(xsi:nil)
                e.nbit(S, 1, 1)?; // true; then EE (0 bits)
            }
            SchemaId::BuiltinTypes => {
                code(e, 1, 2)?; // Sid0: CH
                write_uint(e, S, 2)?; // literal of 0 characters
            }
            SchemaId::Id(s) => {
                code(e, 1, 2)?;
                write_uint(e, S, s.chars().count() as u64 + 2)?;
                write_chars(e, S, s)?;
            }
            SchemaId::Absent => {}
        }
        code(e, 3 - c, 4 - c)?;
    }
    if o.strict() {
        code(e, 2 - h, 4 - h)?;
        h = 3;
    }
    code(e, 3 - h, 4 - h)?;
    Ok(()) // DocEnd: ED (0 bits)
}

/// Reads the code of a state with `n` productions.
fn choice(d: &mut BitDecoder<'_>, n: u32) -> Result<u32> {
    let v = d.nbit(S, crate::coding::width(n))?;
    if v >= n {
        return Err(header_err("event code beyond the options grammar"));
    }
    Ok(v)
}

fn read_u32(d: &mut BitDecoder<'_>, limits: &Limits) -> Result<u32> {
    let v = read_uint(d, S, limits.get_max_integer_octets())?;
    u32::try_from(v)
        .map_err(|_| header_err("options value beyond unsignedInt"))
}

pub(super) fn read(
    d: &mut BitDecoder<'_>,
    limits: &Limits,
) -> Result<Options> {
    let mut b = Options::builder();
    let mut coding = Coding::BitPacked;
    let mut block_size = 1_000_000;
    if choice(d, 2)? == 1 {
        return Err(unsupported(
            "options document with an unknown root element",
        ));
    }
    let mut h = 0; // Header state
    loop {
        let c = choice(d, 4 - h)? + h; // 0 lesscommon, 1 common, 2 strict, 3 EE
        match c {
            0 => {
                let mut l = 0;
                loop {
                    let c = choice(d, 4 - l)? + l; // 0 uncommon, 1 preserve, 2 blockSize, 3 EE
                    match c {
                        0 => {
                            let mut u = 0u32;
                            loop {
                                // Positions in Unc0: 0 alignment, 1
                                // selfContained, 2 valueMaxLength,
                                // 3 valuePartitionCapacity, 4
                                // datatypeRepresentationMap, 5 SE(*), 6
                                // EE.
                                let (n, base) = match u {
                                    0 => (7, 0),
                                    1 => (5, 1),
                                    2 => (4, 2),
                                    3 => (3, 3),
                                    _ => (2, 4),
                                };
                                let mut c = choice(d, n)? + base;
                                if u > 0 && c == base + n - 1 {
                                    c = 6; // EE
                                }
                                match c {
                                    0 => {
                                        coding = if choice(d, 2)? == 0 {
                                            Coding::ByteAligned
                                        } else {
                                            Coding::PreCompression
                                        };
                                        u = 1;
                                    }
                                    1 => {
                                        b = b.self_contained(true);
                                        u = 2;
                                    }
                                    2 => {
                                        b = b.value_max_length(Some(
                                            read_u32(d, limits)?,
                                        ));
                                        u = 3;
                                    }
                                    3 => {
                                        b = b.value_partition_capacity(Some(
                                            read_u32(d, limits)?,
                                        ));
                                        u = 4;
                                    }
                                    4 => {
                                        return Err(unsupported(
                                            "datatypeRepresentationMap in the options",
                                        ));
                                    }
                                    5 => {
                                        return Err(unsupported(
                                            "user meta-data in the options",
                                        ));
                                    }
                                    _ => break,
                                }
                            }
                            l = 1;
                        }
                        1 => {
                            let flags = [
                                Preserve::DTD,
                                Preserve::PREFIXES,
                                Preserve::LEXICAL_VALUES,
                                Preserve::COMMENTS,
                                Preserve::PIS,
                            ];
                            let mut p = Preserve::empty();
                            let mut at = 0usize;
                            loop {
                                let i =
                                    choice(d, (6 - at) as u32)? as usize + at;
                                if i == 5 {
                                    break;
                                }
                                p |= flags[i];
                                at = i + 1;
                            }
                            b = b.preserve(p);
                            l = 2;
                        }
                        2 => {
                            block_size = read_u32(d, limits)?;
                            if block_size == 0 {
                                return Err(header_err("blockSize 0"));
                            }
                            l = 3;
                        }
                        _ => break,
                    }
                }
                h = 1;
            }
            1 => {
                let mut c = 0;
                loop {
                    let k = choice(d, 4 - c)? + c; // 0 compression, 1 fragment, 2 schemaId, 3 EE
                    match k {
                        0 => coding = Coding::Compression,
                        1 => b = b.fragment(true),
                        2 => {
                            let id = if choice(d, 2)? == 0 {
                                if d.nbit(S, 1)? == 1 {
                                    SchemaId::Nil
                                } else {
                                    read_schema_string(d, limits)?
                                }
                            } else {
                                read_schema_string(d, limits)?
                            };
                            b = b.schema_id(id);
                        }
                        _ => break,
                    }
                    c = k + 1;
                }
                h = 2;
            }
            2 => {
                b = b.strict(true);
                h = 3;
            }
            _ => break,
        }
    }
    b.coding(coding)
        .block_size(block_size)
        .build()
        .map_err(|_| header_err("options that cannot be combined"))
}

fn read_schema_string(
    d: &mut BitDecoder<'_>,
    limits: &Limits,
) -> Result<SchemaId> {
    let v = read_uint(d, S, limits.get_max_integer_octets())?;
    if v < 2 {
        return Err(header_err(
            "schemaId is a string-table hit in fresh tables",
        ));
    }
    let len = v - 2;
    if len > limits.get_max_options_bytes() as u64 {
        return Err(Error::new(
            ErrorKind::Limit,
            "options document longer than max_options_bytes",
        ));
    }
    let mut s = alloc::string::String::new();
    read_chars(d, S, len, &mut s)?;
    Ok(if s.is_empty() {
        SchemaId::BuiltinTypes
    } else {
        SchemaId::Id(s.into())
    })
}
