// src/coding/datatypes/big.rs
//
// Integers of any size
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Integers too large for 64 bits, as decimal digits.

use super::*;

/// Reads an Unsigned Integer of any size up to `max_octets` and appends
/// its decimal digits to `out`, without leading zeros ("0" for zero).
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteDecoder, datatypes::read_uint_big};
/// let bytes: Vec<u8> = [0xFF; 9].iter().copied().chain([0x02]).collect();   // 2^64 + 2^63 − 1
/// let mut out = String::new();
/// read_uint_big(&mut ByteDecoder::new(&bytes, &[]), S, 64, &mut out)?;
/// assert_eq!(out, "27670116110564327423");
/// # Ok::<(), exi::Error>(())
/// ```
pub fn read_uint_big<D: Decoder>(
    d: &mut D,
    ch: Channel,
    max_octets: u32,
    out: &mut String,
) -> Result<()> {
    let mut groups = Vec::new();
    read_uint_groups(d, ch, max_octets, &mut groups)?;
    groups_to_decimal(&groups, out);
    Ok(())
}

/// Decodes an Unsigned Integer directly into `i64` without allocating
/// when it fits `0..=i64::MAX`, falling back to decimal digits only
/// when it exceeds `i64::MAX`.
pub(crate) fn read_uint_or_big<D: Decoder>(
    d: &mut D,
    ch: Channel,
    max_octets: u32,
) -> Result<core::result::Result<i64, String>> {
    let mut stack = [0u8; 10];
    let mut len = 0usize;
    let mut v = 0u64;
    let mut shift = 0u32;
    let mut overflow = false;
    loop {
        if len as u32 >= max_octets {
            return Err(err(
                ErrorKind::Limit,
                "unsigned integer longer than max_integer_octets",
            ));
        }
        let b = d.nbit(ch, 8)? as u8;
        let g = b & 0x7F;
        stack[len] = g;
        if !overflow && g != 0 {
            if shift >= 63 || (shift > 56 && (g as u64) >> (63 - shift) != 0) {
                overflow = true;
            } else {
                v |= (g as u64) << shift;
            }
        }
        len += 1;
        if b & 0x80 == 0 {
            if !overflow {
                return Ok(Ok(v as i64));
            }
            let mut out = String::new();
            groups_to_decimal(&stack[..len], &mut out);
            return Ok(Err(out));
        }
        if len == stack.len() {
            let mut groups = Vec::with_capacity(len + 4);
            groups.extend_from_slice(&stack);
            read_uint_groups(d, ch, max_octets, &mut groups)?;
            if !overflow && groups[len..].iter().all(|&x| x == 0) {
                return Ok(Ok(v as i64));
            }
            let mut out = String::new();
            groups_to_decimal(&groups, &mut out);
            return Ok(Err(out));
        }
        shift += 7;
    }
}

/// Decodes a signed Integer directly into `i64` without allocating when
/// it fits, falling back to decimal digits only when outside `i64`.
pub(crate) fn read_int_or_big<D: Decoder>(
    d: &mut D,
    ch: Channel,
    max_octets: u32,
) -> Result<core::result::Result<i64, String>> {
    let negative = read_bool(d, ch)?;
    match read_uint_or_big(d, ch, max_octets)? {
        Ok(m) => Ok(Ok(if negative { !m } else { m })),
        Err(mut digits) => {
            if negative {
                negate(&mut digits);
            }
            Ok(Err(digits))
        }
    }
}

/// Writes an Unsigned Integer given as decimal digits, for values
/// beyond `u64`.
///
/// # Errors
///
/// `ErrorKind::Value` when `digits` is empty or holds anything but
/// ASCII digits.
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::{ByteEncoder, ByteDecoder}, datatypes::*};
/// let mut e = ByteEncoder::new(Vec::new());
/// write_uint_digits(&mut e, S, "27670116110564327423")?;
/// let bytes = e.into_sink();
/// let mut out = String::new();
/// read_uint_big(&mut ByteDecoder::new(&bytes, &[]), S, 64, &mut out)?;
/// assert_eq!(out, "27670116110564327423");
/// assert_eq!(write_uint_digits(&mut ByteEncoder::new(Vec::new()), S, "").unwrap_err().kind(), exi::ErrorKind::Value);
/// assert_eq!(write_uint_digits(&mut ByteEncoder::new(Vec::new()), S, "12a").unwrap_err().kind(), exi::ErrorKind::Value);
/// # Ok::<(), exi::Error>(())
/// ```
pub fn write_uint_digits<E: Encoder>(
    e: &mut E,
    ch: Channel,
    digits: &str,
) -> Result<()> {
    write_integer_digits(e, ch, None, digits)
}

pub(crate) fn write_integer_digits<E: Encoder>(
    e: &mut E,
    ch: Channel,
    sign: Option<bool>,
    digits: &str,
) -> Result<()> {
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(err(ErrorKind::Value, "not a string of decimal digits"));
    }
    let mut num: Vec<u8> = digits.bytes().map(|b| b - b'0').collect();
    if let Some(negative) = sign {
        write_bool(e, ch, negative)?;
        if negative {
            // As in write_int, the magnitude of a negative is |v| - 1.
            for d in num.iter_mut().rev() {
                if *d != 0 {
                    *d -= 1;
                    break;
                }
                *d = 9;
            }
        }
    }
    // Repeated division by 128 gives the groups, least significant
    // first.
    let mut next = Vec::with_capacity(num.len());
    let mut groups = Vec::new();
    loop {
        let mut rem: u32 = 0;
        next.clear();
        for &dgt in &num {
            let cur = rem * 10 + dgt as u32;
            let q = cur / 128;
            rem = cur % 128;
            if !next.is_empty() || q != 0 {
                next.push(q as u8);
            }
        }
        groups.push(rem as u8);
        if next.is_empty() {
            break;
        }
        core::mem::swap(&mut num, &mut next);
    }
    let last = groups.len() - 1;
    for (i, g) in groups.iter().enumerate() {
        let more = if i < last { 0x80 } else { 0 };
        e.nbit(ch, (*g as u32) | more, 8)?;
    }
    Ok(())
}

/// Reads an Integer of any size and appends `-` (when negative) and its
/// decimal digits.
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteDecoder, datatypes::read_int_big};
/// let mut out = String::new();
/// // Sign negative (0x01), then magnitude 2^64 + 2^63 − 1 → value −(2^64 + 2^63)
/// let mut bytes = vec![0x01];
/// bytes.extend([0xFF; 9]);
/// bytes.push(0x02);
/// read_int_big(&mut ByteDecoder::new(&bytes, &[]), S, 64, &mut out)?;
/// assert_eq!(out, "-27670116110564327424");
/// # Ok::<(), exi::Error>(())
/// ```
pub fn read_int_big<D: Decoder>(
    d: &mut D,
    ch: Channel,
    max_octets: u32,
    out: &mut String,
) -> Result<()> {
    let negative = read_bool(d, ch)?;
    let mut digits = String::new();
    read_uint_big(d, ch, max_octets, &mut digits)?;
    if negative {
        negate(&mut digits);
    }
    out.push_str(&digits);
    Ok(())
}

/// Decimal digits of a number given as base-128 groups, least
/// significant first.
fn groups_to_decimal(groups: &[u8], out: &mut String) {
    // Little-endian base 10^9 limbs.
    let mut limbs: Vec<u32> = Vec::new();
    for &g in groups.iter().rev() {
        let mut carry = g as u64;
        for l in limbs.iter_mut() {
            let v = (*l as u64) * 128 + carry;
            *l = (v % 1_000_000_000) as u32;
            carry = v / 1_000_000_000;
        }
        while carry != 0 {
            limbs.push((carry % 1_000_000_000) as u32);
            carry /= 1_000_000_000;
        }
    }
    match limbs.last() {
        None => out.push('0'),
        Some(top) => {
            use core::fmt::Write;
            let _ = write!(out, "{top}");
            for l in limbs.iter().rev().skip(1) {
                let _ = write!(out, "{l:09}");
            }
        }
    }
}

/// The value `−m − 1` of a negative Integer whose magnitude is the
/// decimal digits `m`: one is added and a `-` put before.
fn negate(digits: &mut String) {
    // Trailing nines become zeros, and the digit before them goes up.
    let nines = digits.len() - digits.trim_end_matches('9').len();
    digits.truncate(digits.len() - nines);
    let up = match digits.pop() {
        Some(d) => (d as u8 + 1) as char,
        None => '1',
    };
    digits.push(up);
    digits.extend(core::iter::repeat_n('0', nines));
    digits.insert(0, '-');
}

fn read_uint_groups<D: Decoder>(
    d: &mut D,
    ch: Channel,
    max_octets: u32,
    groups: &mut Vec<u8>,
) -> Result<()> {
    loop {
        if groups.len() as u64 >= max_octets as u64 {
            return Err(err(
                ErrorKind::Limit,
                "unsigned integer longer than max_integer_octets",
            ));
        }
        let b = d.nbit(ch, 8)? as u8;
        groups.push(b & 0x7F);
        if b & 0x80 == 0 {
            return Ok(());
        }
    }
}

#[test]
fn negate_carries_through_nines() {
    for (m, v) in [
        ("0", "-1"),
        ("8", "-9"),
        ("9", "-10"),
        ("199", "-200"),
        ("999", "-1000"),
        ("27670116110564327423", "-27670116110564327424"),
    ] {
        let mut digits = String::from(m);
        negate(&mut digits);
        assert_eq!(digits, v, "{m}");
    }
}
