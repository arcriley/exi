// src/coding/datatypes/integer.rs
//
// Integers
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Unsigned Integer, Integer and bounded Integer (EXI §7.1.5, §7.1.6).

use super::*;

/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteEncoder, datatypes::write_uint};
/// let enc = |v: u64| { let mut e = ByteEncoder::new(Vec::new()); write_uint(&mut e, S, v).unwrap(); e.into_sink() };
/// assert_eq!(enc(0), [0x00]);
/// assert_eq!(enc(127), [0x7F]);
/// assert_eq!(enc(128), [0x80, 0x01]);
/// assert_eq!(enc(300), [0xAC, 0x02]);
/// assert_eq!(enc(u64::MAX), [0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01]);
/// ```
pub fn write_uint<E: Encoder>(e: &mut E, ch: Channel, v: u64) -> Result<()> {
    let mut v = v;
    loop {
        let group = (v & 0x7F) as u32;
        v >>= 7;
        if v == 0 {
            return e.nbit(ch, group, 8);
        }
        e.nbit(ch, group | 0x80, 8)?;
    }
}

/// # Errors
///
/// `ErrorKind::Limit` when the value takes more than `max_octets`
/// octets; `ErrorKind::Value` when it exceeds `u64` (read it with
/// [`read_uint_big`]); `ErrorKind::Truncated` when input ends.
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteDecoder, datatypes::read_uint};
/// use exi::ErrorKind;
/// let dec = |b: &[u8], max| read_uint(&mut ByteDecoder::new(b, &[]), S, max);
/// assert_eq!(dec(&[0xAC, 0x02], 64)?, 300);
/// assert_eq!(dec(&[0x80, 0x00], 64)?, 0);                          // more octets than needed
/// assert_eq!(dec(&[0xFF; 9].iter().copied().chain([0x01]).collect::<Vec<_>>(), 64)?, u64::MAX);
/// assert_eq!(dec(&[0xFF; 9].iter().copied().chain([0x02]).collect::<Vec<_>>(), 64).unwrap_err().kind(), ErrorKind::Value);
/// assert_eq!(dec(&[0x80, 0x80, 0x01], 2).unwrap_err().kind(), ErrorKind::Limit);
/// assert_eq!(dec(&[0x80, 0x80, 0x01], 3)?, 16_384);                // exactly the limit
/// assert_eq!(dec(&[0x80], 64).unwrap_err().kind(), ErrorKind::Truncated);
/// # Ok::<(), exi::Error>(())
/// ```
#[inline]
pub fn read_uint<D: Decoder>(
    d: &mut D,
    ch: Channel,
    max_octets: u32,
) -> Result<u64> {
    let mut v: u64 = 0;
    let mut shift: u32 = 0;
    let mut n: u32 = 0;
    loop {
        if n >= max_octets {
            return Err(err(
                ErrorKind::Limit,
                "unsigned integer longer than max_integer_octets",
            ));
        }
        let b = d.nbit(ch, 8)?;
        n += 1;
        let group = (b & 0x7F) as u64;
        if group != 0 {
            if shift >= 64 || (shift > 57 && group >> (64 - shift) != 0) {
                return Err(err(
                    ErrorKind::Value,
                    "unsigned integer exceeds 64 bits",
                ));
            }
            v |= group << shift;
        }
        if b & 0x80 == 0 {
            return Ok(v);
        }
        shift += 7;
    }
}

/// An unbounded Integer.
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteEncoder, datatypes::write_int};
/// let enc = |v: i64| { let mut e = ByteEncoder::new(Vec::new()); write_int(&mut e, S, v).unwrap(); e.into_sink() };
/// assert_eq!(enc(0), [0x00, 0x00]);
/// assert_eq!(enc(5), [0x00, 0x05]);
/// assert_eq!(enc(-1), [0x01, 0x00]);                  // magnitude −(−1) − 1 = 0
/// assert_eq!(enc(i64::MAX), [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F]);
/// assert_eq!(enc(i64::MIN), [0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F]);
/// ```
pub fn write_int<E: Encoder>(e: &mut E, ch: Channel, v: i64) -> Result<()> {
    write_bool(e, ch, v < 0)?;
    // `!v` is `−v − 1`, the magnitude of a negative.
    write_uint(e, ch, if v < 0 { !v } else { v } as u64)
}

/// # Errors
///
/// As [`read_uint`]; `ErrorKind::Value` when the value is outside `i64`
/// (read it with [`read_int_big`]).
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteDecoder, datatypes::read_int};
/// let dec = |b: &[u8]| read_int(&mut ByteDecoder::new(b, &[]), S, 64);
/// assert_eq!(dec(&[0x01, 0x00])?, -1);
/// assert_eq!(dec(&[0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F])?, i64::MIN);
/// assert_eq!(dec(&[0x00, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x01]).unwrap_err().kind(),
///            exi::ErrorKind::Value);                    // 2^63 does not fit
/// # Ok::<(), exi::Error>(())
/// ```
pub fn read_int<D: Decoder>(
    d: &mut D,
    ch: Channel,
    max_octets: u32,
) -> Result<i64> {
    let negative = read_bool(d, ch)?;
    let m = read_uint(d, ch, max_octets)?;
    if m > i64::MAX as u64 {
        return Err(err(ErrorKind::Value, "integer outside i64"));
    }
    Ok(if negative { !(m as i64) } else { m as i64 })
}

fn bounded_width(min: i64, max: i64) -> Result<(i128, u8)> {
    let range = max as i128 - min as i128 + 1;
    if !(1..=4096).contains(&range) {
        return Err(err(
            ErrorKind::Internal,
            "bounded integer range must hold 1 to 4096 values",
        ));
    }
    Ok((range, width(range as u32)))
}

/// An Integer whose type has `max − min + 1 ≤ 4096` values.
///
/// # Errors
///
/// `ErrorKind::Value` when `v` is outside `min..=max`;
/// `ErrorKind::Internal` when the range has more than 4096 values.
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteEncoder, datatypes::write_bounded};
/// let enc = |v, min, max| { let mut e = ByteEncoder::new(Vec::new()); write_bounded(&mut e, S, v, min, max).map(|_| e.into_sink()) };
/// assert_eq!(enc(37, 0, 100)?, [37]);                          // 101 values: 7 bits
/// assert_eq!(enc(-10, -10, 10)?, [0]);                         // offset from min
/// assert_eq!(enc(5, 5, 5)?, Vec::<u8>::new());                // one value: 0 bits
/// assert_eq!(enc(4095, 0, 4095)?, [0xFF, 0x0F]);              // 4096 values: 12 bits
/// assert_eq!(enc(101, 0, 100).unwrap_err().kind(), exi::ErrorKind::Value);
/// assert_eq!(enc(0, 0, 4096).unwrap_err().kind(), exi::ErrorKind::Internal);
/// # Ok::<(), exi::Error>(())
/// ```
pub fn write_bounded<E: Encoder>(
    e: &mut E,
    ch: Channel,
    v: i64,
    min: i64,
    max: i64,
) -> Result<()> {
    let (_, w) = bounded_width(min, max)?;
    if v < min || v > max {
        return Err(err(ErrorKind::Value, "integer outside its type's range"));
    }
    e.nbit(ch, (v as i128 - min as i128) as u32, w)
}

/// # Errors
///
/// `ErrorKind::Value` when the n-bit value exceeds `max − min`.
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteDecoder, datatypes::read_bounded};
/// let dec = |b: &[u8], min, max| read_bounded(&mut ByteDecoder::new(b, &[]), S, min, max);
/// assert_eq!(dec(&[37], 0, 100)?, 37);
/// assert_eq!(dec(&[], 5, 5)?, 5);
/// assert_eq!(dec(&[101], 0, 100).unwrap_err().kind(), exi::ErrorKind::Value);
/// assert_eq!(dec(&[0], 0, 4096).unwrap_err().kind(), exi::ErrorKind::Internal);
/// # Ok::<(), exi::Error>(())
/// ```
pub fn read_bounded<D: Decoder>(
    d: &mut D,
    ch: Channel,
    min: i64,
    max: i64,
) -> Result<i64> {
    let (range, w) = bounded_width(min, max)?;
    let x = d.nbit(ch, w)? as i128;
    if x >= range {
        return Err(err(ErrorKind::Value, "bounded integer beyond its range"));
    }
    Ok((min as i128 + x) as i64)
}
