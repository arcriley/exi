// src/coding/names/value.rs
//
// String values
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! String values: hits in the value tables, and literals.

use super::*;

/// Writes a string value of `name` in [`Channel::Value`]`(name)`: a
/// local hit, a global hit, or a literal, which is added when the value
/// rules keep it.
pub fn write_value<E: Encoder>(
    e: &mut E,
    t: &mut SessionTables<'_>,
    name: NameId,
    s: &str,
) -> Result<()> {
    let ch = Channel::Value(name);
    match t.find_value_str(name, s) {
        ValueHit::Local(n) => {
            write_uint(e, ch, 0)?;
            e.nbit(ch, n, width(t.local_value_count(name)))
        }
        ValueHit::Global(n) => {
            write_uint(e, ch, 1)?;
            e.nbit(ch, n, width(t.global_value_count()))
        }
        ValueHit::Miss => {
            t.add_value(name, s)?;
            write_uint(e, ch, s.chars().count() as u64 + 2)?;
            write_chars(e, ch, s)
        }
    }
}

/// How a string value arrived.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ValueRead {
    /// A hit: the value is this global string.
    Hit(ValueId),
    /// A literal, now in the caller's buffer. `Some` when the tables
    /// kept it.
    Literal(Option<ValueId>),
}

/// Reads a string value of `name`. A literal is appended to `out`.
///
/// # Errors
///
/// `ErrorKind::Grammar` for a local or global number the partition does
/// not have (with local partitions off, any local hit);
/// `ErrorKind::Limit` for a literal beyond `max_value_chars`.
pub fn read_value<D: Decoder, T: ReadTables + ?Sized>(
    d: &mut D,
    t: &mut T,
    name: NameId,
    limits: &Limits,
    out: &mut String,
) -> Result<ValueRead> {
    let ch = Channel::Value(name);
    let v = read_uint(d, ch, limits.get_max_integer_octets())?;
    match v {
        0 | 1 => read_hit(d, t, name, v),
        _ => {
            let len = v - 2;
            check_literal(len, limits)?;
            let start = out.len();
            read_chars(d, ch, len, out)?;
            let kept = t.add_value(name, &out[start..])?;
            Ok(ValueRead::Literal(kept))
        }
    }
}

pub(crate) fn read_hit<D: Decoder, T: ReadTables + ?Sized>(
    d: &mut D,
    t: &T,
    name: NameId,
    v: u64,
) -> Result<ValueRead> {
    let ch = Channel::Value(name);
    match v {
        0 => {
            if !t.values().rules().get_local_partitions() {
                return Err(grammar(
                    "local value hit without local value partitions",
                ));
            }
            let count = t.local_value_count(name);
            if count == 0 {
                return Err(grammar("local value number not assigned"));
            }
            let n = d.nbit(ch, width(count))?;
            t.value_hit(name, true, n)
                .ok_or_else(|| grammar("local value number not assigned"))
        }
        _ => {
            let n = d.nbit(ch, width(t.global_value_count()))?;
            t.value_hit(name, false, n).ok_or_else(|| {
                grammar("global value number beyond the partition")
            })
        }
    }
}
