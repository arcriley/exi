// src/coding/datatypes/number.rs
//
// Decimals and floats
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Decimal and Float (EXI §7.1.3, §7.1.4).

use super::*;

/// # Errors
///
/// `ErrorKind::Value` when `fraction ≥ 10^fraction_digits` or
/// `fraction_digits > 19`.
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::{ByteEncoder, ByteDecoder}, datatypes::*};
/// use exi::Decimal;
/// let enc = |d| { let mut e = ByteEncoder::new(Vec::new()); write_decimal(&mut e, S, &d).map(|_| e.into_sink()) };
/// assert_eq!(enc(Decimal::new(false, 3, 5, 2))?, [0x00, 0x03, 0x32]);   // fraction 05 → 50
/// assert_eq!(enc(Decimal::new(true, 0, 5, 1))?, [0x01, 0x00, 0x05]);
/// assert_eq!(enc(Decimal::new(false, 7, 0, 0))?, [0x00, 0x07, 0x00]);
/// assert_eq!(enc(Decimal::new(false, 1, 10, 1)).unwrap_err().kind(), exi::ErrorKind::Value);
/// assert!(enc(Decimal::new(false, 0, 9_999_999_999_999_999_999, 19)).is_ok());
/// assert_eq!(enc(Decimal::new(false, 0, u64::MAX, 19)).unwrap_err().kind(), exi::ErrorKind::Value); // 20 digits
/// let back = read_decimal(&mut ByteDecoder::new(&[0x00, 0x03, 0x32], &[]), S, 64)?;
/// assert_eq!(back, Decimal::new(false, 3, 5, 2));
/// let trailing = read_decimal(&mut ByteDecoder::new(&[0x00, 0x03, 0x05], &[]), S, 64)?;
/// assert_eq!(trailing, Decimal::new(false, 3, 5, 1));               // 3.50 was sent as 3.5
/// # Ok::<(), exi::Error>(())
/// ```
pub fn write_decimal<E: Encoder>(
    e: &mut E,
    ch: Channel,
    d: &Decimal,
) -> Result<()> {
    if !fraction_fits(d.fraction, d.fraction_digits) {
        return Err(err(
            ErrorKind::Value,
            "decimal fraction has more digits than fraction_digits",
        ));
    }
    write_bool(e, ch, d.negative)?;
    write_uint(e, ch, d.integral)?;
    write_uint(e, ch, reverse_digits(d.fraction, d.fraction_digits))
}

/// # Errors
///
/// As [`read_uint`]; `ErrorKind::Unsupported` when a part exceeds `u64`
/// or the fraction has more than 19 digits (big decimals come later).
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteDecoder, datatypes::read_decimal};
/// use exi::{Decimal, ErrorKind};
/// assert_eq!(read_decimal(&mut ByteDecoder::new(&[0x01, 0x00, 0x05], &[]), S, 64)?, Decimal::new(true, 0, 5, 1));
/// let mut too_big = vec![0x00];
/// too_big.extend([0xFF; 9]);
/// too_big.push(0x02);
/// assert_eq!(read_decimal(&mut ByteDecoder::new(&too_big, &[]), S, 64).unwrap_err().kind(), ErrorKind::Unsupported);
/// # Ok::<(), exi::Error>(())
/// ```
pub fn read_decimal<D: Decoder>(
    d: &mut D,
    ch: Channel,
    max_octets: u32,
) -> Result<Decimal> {
    let big = |e: Error| {
        if e.kind() == ErrorKind::Value {
            err(ErrorKind::Unsupported, "decimal part beyond 64 bits")
        } else {
            e
        }
    };
    let negative = read_bool(d, ch)?;
    let integral = read_uint(d, ch, max_octets).map_err(big)?;
    let rev = read_uint(d, ch, max_octets).map_err(big)?;
    let (fraction, fraction_digits) = unreverse(rev).ok_or_else(|| {
        err(ErrorKind::Unsupported, "decimal fraction beyond 19 digits")
    })?;
    Ok(Decimal { negative, integral, fraction, fraction_digits })
}

/// # Errors
///
/// `ErrorKind::Value` when the exponent is outside `−16383..=16383` and
/// the value is not a special value.
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteEncoder, datatypes::write_float};
/// use exi::Float;
/// let enc = |f| { let mut e = ByteEncoder::new(Vec::new()); write_float(&mut e, S, f).map(|_| e.into_sink()) };
/// assert_eq!(enc(Float { mantissa: 2153, exponent: -2 })?, [0x00, 0xE9, 0x10, 0x01, 0x01]);
/// assert_eq!(enc(Float::INFINITY)?, [0x00, 0x01, 0x01, 0xFF, 0x7F]);    // exponent −16384
/// assert_eq!(enc(Float { mantissa: 1, exponent: 16383 })?.len(), 5);
/// assert_eq!(enc(Float { mantissa: 1, exponent: i16::MAX }).unwrap_err().kind(), exi::ErrorKind::Value);
/// # Ok::<(), exi::Error>(())
/// ```
pub fn write_float<E: Encoder>(
    e: &mut E,
    ch: Channel,
    f: Float,
) -> Result<()> {
    if f.exponent != Float::SPECIAL_EXPONENT
        && !(Float::MIN_EXPONENT..=Float::MAX_EXPONENT).contains(&f.exponent)
    {
        return Err(err(ErrorKind::Value, "float exponent out of range"));
    }
    write_int(e, ch, f.mantissa)?;
    write_int(e, ch, f.exponent as i64)
}

/// # Errors
///
/// `ErrorKind::Value` when the mantissa exceeds `i64` or the exponent
/// is outside `−16384..=16383`.
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::{ByteEncoder, ByteDecoder}, datatypes::*};
/// use exi::{ErrorKind, Float};
/// let mut e = ByteEncoder::new(Vec::new());
/// write_float(&mut e, S, Float::INFINITY)?;
/// let bytes = e.into_sink();
/// assert_eq!(read_float(&mut ByteDecoder::new(&bytes, &[]), S, 64)?, Float::INFINITY);
/// // Exponent 16384: sign 0, magnitude 16384 (0x80, 0x80, 0x01).
/// assert_eq!(read_float(&mut ByteDecoder::new(&[0x00, 0x01, 0x00, 0x80, 0x80, 0x01], &[]), S, 64).unwrap_err().kind(), ErrorKind::Value);
/// # Ok::<(), exi::Error>(())
/// ```
pub fn read_float<D: Decoder>(
    d: &mut D,
    ch: Channel,
    max_octets: u32,
) -> Result<Float> {
    let mantissa = read_int(d, ch, max_octets)?;
    let exponent = read_int(d, ch, max_octets)?;
    if !(Float::SPECIAL_EXPONENT as i64..=Float::MAX_EXPONENT as i64)
        .contains(&exponent)
    {
        return Err(err(ErrorKind::Value, "float exponent out of range"));
    }
    Ok(Float { mantissa, exponent: exponent as i16 })
}

/// True when `v` has at most `digits` digits and `digits ≤ 19`.
/// 10^19 still fits a `u64`, so 19 digits is checked too: `u64::MAX`
/// has 20.
pub(super) fn fraction_fits(v: u64, digits: u8) -> bool {
    10u64.checked_pow(digits as u32).is_some_and(|limit| v < limit)
}

/// The digits of `v` reversed, as a number: 50 → 5 reads "05" written
/// as 50.
pub(super) fn reverse_digits(v: u64, digits: u8) -> u64 {
    let mut r = 0u64;
    let mut x = v;
    for _ in 0..digits {
        r = r * 10 + x % 10;
        x /= 10;
    }
    r
}

/// The reverse of a value read from the wire: returns (fraction, digit
/// count).
pub(super) fn unreverse(rev: u64) -> Option<(u64, u8)> {
    if rev == 0 {
        return Some((0, 0));
    }
    let mut digits = 0u8;
    let mut x = rev;
    let mut f = 0u64;
    while x != 0 {
        f = f * 10 + x % 10;
        x /= 10;
        digits += 1;
    }
    if digits > 19 { None } else { Some((f, digits)) }
}
