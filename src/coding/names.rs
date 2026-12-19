// src/coding/names.rs
//
// Name, namespace declaration and string value coding
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Every function here looks a string up in the [`SessionTables`] and
//! writes its number when found, or writes it as a literal and adds it,
//! exactly as the decoder will. Readers use the matching `read_`
//! function and add the same entries in the same order.
//!
//! # Rules
//!
//! `m` is the number of entries in the partition at the moment of the
//! call. All widths are `width(x) = ceil(log2 x)`, 0 for `x ≤ 1`.
//!
//! | Item | Found (hit) | Not found (miss) |
//! |---|---|---|
//! | URI | n-bit `number + 1`, `n = width(m + 1)` | n-bit 0, then the URI as a String literal; it is added |
//! | Local name | Unsigned Integer 0, then n-bit `number`, `n = width(m)` | Unsigned Integer `length + 1`, then the characters (no separate length); it is added |
//! | Prefix in an NS event | n-bit `number + 1`, `n = width(m + 1)` | n-bit 0, then the prefix as a String literal; it is added |
//! | Prefix of an SE or AT name (only with `Preserve.prefixes`) | n-bit `number`, `n = width(m)`, among the prefixes of the name's URI | — (see below) |
//! | String value | Unsigned Integer 0, then n-bit local number, `n = width(local_value_count(name))`; or Unsigned Integer 1, then n-bit global number, `n = width(global_value_count())` | Unsigned Integer `length + 2`, then the characters; added when the value rules keep it |
//!
//! A name is written as its URI, then its local name, then (with
//! `Preserve.prefixes`) its prefix. An NS event is its URI, its prefix,
//! then `local_element_ns` as a Boolean.
//!
//! **Prefixes of SE names.** A start element's own prefix is often
//! declared by an NS event that comes after the SE. So: when the URI
//! has no prefixes yet (`m = 0`), the SE writes no prefix; when it has
//! some, the SE writes the index of its prefix if that prefix is
//! already declared, otherwise 0. In both cases, when one of the
//! element's NS events has `local_element_ns = true`, that event's
//! prefix is the element's prefix. A writer sets `local_element_ns` on
//! the NS event declaring the element's prefix, when the element
//! declares it. Attribute names always come after the element's NS
//! events, so their prefixes are always declared; an attribute whose
//! URI has no prefix is `ErrorKind::Grammar` for readers.
//!
//! **Lengths count characters.** Literals are limited by
//! `Limits::max_value_chars` before any memory is reserved.
//!
//! The order of a string value's checks: local partition first, then
//! global (R10).

use alloc::string::String;

use crate::coding::datatypes::{
    read_bool, read_chars, read_uint, write_bool, write_chars, write_string,
    write_uint,
};
use crate::coding::width;
use crate::coding::{Channel, Decoder, Encoder};
use crate::event::NsDecl;
use crate::strings::ValueId;
use crate::tables::SessionTables;
use crate::tables::ValueHit;
use crate::{Error, ErrorKind, Limits, Name, NameId, Result};

const S: Channel = Channel::Structure;

fn grammar(detail: &'static str) -> Error {
    Error::new(ErrorKind::Grammar, detail)
}

/// `ErrorKind::Limit` for a literal longer than `max_value_chars`,
/// checked before any memory is reserved.
fn check_literal(len: u64, limits: &Limits) -> Result<()> {
    if len > limits.get_max_value_chars() {
        return Err(Error::new(
            ErrorKind::Limit,
            "literal longer than max_value_chars",
        ));
    }
    Ok(())
}

/// Reads a literal of `len` characters into a new string, within
/// `max_value_chars`.
fn read_literal<D: Decoder>(
    d: &mut D,
    ch: Channel,
    len: u64,
    limits: &Limits,
) -> Result<String> {
    check_literal(len, limits)?;
    let mut s = String::new();
    read_chars(d, ch, len, &mut s)?;
    Ok(s)
}

/// A URI or an NS event's prefix, among `m` entries: n-bit `number +
/// 1` for `hit`, else n-bit 0 and the String literal `s`, added first
/// with `add`. Returns the number.
fn write_entry<E: Encoder>(
    e: &mut E,
    m: u32,
    hit: Option<u32>,
    s: &str,
    add: impl FnOnce() -> Result<u32>,
) -> Result<u32> {
    let w = width(m + 1);
    match hit {
        Some(n) => {
            e.nbit(S, n + 1, w)?;
            Ok(n)
        }
        None => {
            let n = add()?;
            e.nbit(S, 0, w)?;
            write_string(e, S, s)?;
            Ok(n)
        }
    }
}

/// Reads what [`write_entry`] writes; a literal is added with `add`.
/// `beyond` is the error for a number the `m` entries do not have.
fn read_entry<D: Decoder, T: ?Sized>(
    d: &mut D,
    t: &mut T,
    m: u32,
    limits: &Limits,
    add: impl FnOnce(&mut T, &str) -> Result<u32>,
    beyond: &'static str,
) -> Result<u32> {
    let v = d.nbit(S, width(m + 1))?;
    if v == 0 {
        let len = read_uint(d, S, limits.get_max_integer_octets())?;
        let s = read_literal(d, S, len, limits)?;
        add(t, &s)
    } else if v - 1 < m {
        Ok(v - 1)
    } else {
        Err(grammar(beyond))
    }
}

/// Writes a URI and returns its number, adding it on a miss.
pub fn write_uri<E: Encoder>(
    e: &mut E,
    t: &mut SessionTables<'_>,
    uri: &str,
) -> Result<u32> {
    let hit = t.find_uri_str(uri);
    write_entry(e, t.uri_count(), hit, uri, || t.add_uri(uri))
}

/// # Errors
///
/// `ErrorKind::Grammar` for a number the partition does not have;
/// `ErrorKind::Limit` for a literal beyond `max_value_chars` or a table
/// limit.
pub fn read_uri<D: Decoder, T: ReadTables + ?Sized>(
    d: &mut D,
    t: &mut T,
    limits: &Limits,
) -> Result<u32> {
    let m = t.uri_count();
    read_entry(d, t, m, limits, T::add_uri, "URI number beyond the partition")
}

/// Writes a local name in the partition of URI number `uri` and returns
/// its number.
pub fn write_local<E: Encoder>(
    e: &mut E,
    t: &mut SessionTables<'_>,
    uri: u32,
    local: &str,
) -> Result<u32> {
    let m = t.local_count(uri);
    let hit =
        t.global_strings_local(local).and_then(|id| t.find_local(uri, id));
    match hit {
        Some(n) => {
            write_uint(e, S, 0)?;
            e.nbit(S, n, width(m))?;
            Ok(n)
        }
        None => {
            let n = t.add_local(uri, local)?;
            write_uint(e, S, local.chars().count() as u64 + 1)?;
            write_chars(e, S, local)?;
            Ok(n)
        }
    }
}

/// # Errors
///
/// As [`read_uri`].
pub fn read_local<D: Decoder, T: ReadTables + ?Sized>(
    d: &mut D,
    t: &mut T,
    uri: u32,
    limits: &Limits,
) -> Result<u32> {
    let m = t.local_count(uri);
    let v = read_uint(d, S, limits.get_max_integer_octets())?;
    if v == 0 {
        let n = d.nbit(S, width(m))?;
        if n >= m {
            return Err(grammar("local-name number beyond the partition"));
        }
        Ok(n)
    } else {
        let s = read_literal(d, S, v - 1, limits)?;
        t.add_local(uri, &s)
    }
}

/// Writes a name (URI, local name, and the prefix when `prefixes` is
/// true) and returns its numbers.
pub fn write_name<E: Encoder>(
    e: &mut E,
    t: &mut SessionTables<'_>,
    name: Name<'_>,
    prefixes: bool,
) -> Result<NameId> {
    let uri = write_uri(e, t, name.uri())?;
    let local = write_local(e, t, uri, name.local_name())?;
    if prefixes {
        write_prefix(e, t, uri, name.prefix())?;
    }
    Ok(NameId { uri, local })
}

/// Reads a name. Returns its numbers and the prefix number when
/// prefixes are written and the URI has prefixes (module
/// documentation).
pub fn read_name<D: Decoder, T: ReadTables + ?Sized>(
    d: &mut D,
    t: &mut T,
    prefixes: bool,
    limits: &Limits,
) -> Result<(NameId, Option<u32>)> {
    let uri = read_uri(d, t, limits)?;
    let local = read_local(d, t, uri, limits)?;
    let prefix = if prefixes { read_prefix(d, t, uri)? } else { None };
    Ok((NameId { uri, local }, prefix))
}

/// Writes a QName prefix for a known URI. An unknown prefix uses index
/// zero.
pub(crate) fn write_prefix<E: Encoder>(
    e: &mut E,
    t: &SessionTables<'_>,
    uri: u32,
    prefix: Option<&str>,
) -> Result<()> {
    let m = t.prefix_count(uri);
    if m == 0 {
        return Ok(());
    }
    let idx = prefix
        .and_then(|p| t.global_strings_prefix(p))
        .and_then(|id| t.find_prefix(uri, id))
        .unwrap_or(0);
    e.nbit(S, idx, width(m))
}

/// Reads a QName prefix for a known URI. An empty partition has no
/// prefix field.
pub(crate) fn read_prefix<D: Decoder, T: ReadTables + ?Sized>(
    d: &mut D,
    t: &T,
    uri: u32,
) -> Result<Option<u32>> {
    let m = t.prefix_count(uri);
    if m == 0 {
        return Ok(None);
    }
    let n = d.nbit(S, width(m))?;
    if n >= m {
        return Err(grammar("prefix number beyond the partition"));
    }
    Ok(Some(n))
}

/// Writes an NS event's content: URI, prefix, `local_element_ns`.
pub fn write_ns<E: Encoder>(
    e: &mut E,
    t: &mut SessionTables<'_>,
    ns: NsDecl<'_>,
) -> Result<()> {
    let uri = write_uri(e, t, ns.uri)?;
    let hit = t
        .global_strings_prefix(ns.prefix)
        .and_then(|id| t.find_prefix(uri, id));
    let m = t.prefix_count(uri);
    write_entry(e, m, hit, ns.prefix, || t.add_prefix(uri, ns.prefix))?;
    write_bool(e, S, ns.local_element_ns)
}

/// Reads an NS event's content. Returns `(uri number, prefix number,
/// local_element_ns)`.
pub fn read_ns<D: Decoder, T: ReadTables + ?Sized>(
    d: &mut D,
    t: &mut T,
    limits: &Limits,
) -> Result<(u32, u32, bool)> {
    let uri = read_uri(d, t, limits)?;
    let m = t.prefix_count(uri);
    let prefix = read_entry(
        d,
        t,
        m,
        limits,
        |t, s| t.add_prefix(uri, s),
        "prefix number beyond the partition",
    )?;
    Ok((uri, prefix, read_bool(d, S)?))
}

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

/// What the read functions need from session tables. Implemented by
/// [`SessionTables`]; readers also implement it with a view that only
/// counts additions, to try an event on input that may be incomplete
/// without changing the tables.
pub trait ReadTables {
    fn uri_count(&self) -> u32;
    fn add_uri(&mut self, s: &str) -> Result<u32>;
    fn local_count(&self, uri: u32) -> u32;
    fn add_local(&mut self, uri: u32, s: &str) -> Result<u32>;
    fn prefix_count(&self, uri: u32) -> u32;
    fn add_prefix(&mut self, uri: u32, s: &str) -> Result<u32>;
    fn values(&self) -> &SessionTables<'_>;
    fn add_value(
        &mut self,
        name: NameId,
        s: &str,
    ) -> Result<Option<crate::strings::ValueId>>;
    /// Called before one event adds more than one value (a list of
    /// strings). Tables that cannot take back an added value when a
    /// later one is cut off refuse.
    fn several_values(&mut self) -> Result<()> {
        Ok(())
    }
    /// Values in the global value partition.
    fn global_value_count(&self) -> u32 {
        self.values().global_value_count()
    }
    /// Numbers assigned in the local value partition of `name`.
    fn local_value_count(&self, name: NameId) -> u32 {
        self.values().local_value_count(name)
    }
    /// The value a hit names: local number `n` of `name`, or global
    /// number `n`.
    fn value_hit(
        &self,
        name: NameId,
        local: bool,
        n: u32,
    ) -> Option<ValueRead> {
        let t = self.values();
        let id = if local {
            t.local_values(name)?.get(n)
        } else {
            t.global_value(n)
        };
        id.map(ValueRead::Hit)
    }
}

impl ReadTables for SessionTables<'_> {
    fn uri_count(&self) -> u32 {
        SessionTables::uri_count(self)
    }
    fn add_uri(&mut self, s: &str) -> Result<u32> {
        SessionTables::add_uri(self, s)
    }
    fn local_count(&self, uri: u32) -> u32 {
        SessionTables::local_count(self, uri)
    }
    fn add_local(&mut self, uri: u32, s: &str) -> Result<u32> {
        SessionTables::add_local(self, uri, s)
    }
    fn prefix_count(&self, uri: u32) -> u32 {
        SessionTables::prefix_count(self, uri)
    }
    fn add_prefix(&mut self, uri: u32, s: &str) -> Result<u32> {
        SessionTables::add_prefix(self, uri, s)
    }
    fn values(&self) -> &SessionTables<'_> {
        self
    }
    fn add_value(
        &mut self,
        name: NameId,
        s: &str,
    ) -> Result<Option<crate::strings::ValueId>> {
        SessionTables::add_value(self, name, s)
    }
}
