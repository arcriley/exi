// src/coding/datatypes.rs
//
// EXI datatype encoding and decoding
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Each function is the complete rule for its datatype. Examples use
//! byte-aligned coding, where each n-bit value is whole octets (see
//! [`crate::coding`]).
//!
//! | Datatype | Representation |
//! |---|---|
//! | Unsigned Integer | 7 value bits per octet, least significant group first; the high bit of each octet is 1 when another octet follows. Each octet is an 8-bit n-bit value, so in bit-packed coding it is 8 bits at any bit position |
//! | Integer (unbounded) | a Boolean sign (1 = negative), then an Unsigned Integer magnitude; for a negative value the magnitude stored is `−value − 1` |
//! | Integer (bounded range of 4096 values or fewer) | an n-bit value `value − min`, `n = width(max − min + 1)` |
//! | Boolean | 1 bit (1 = true); 2 bits when the type has a pattern facet: 0 `false`, 1 `0`, 2 `true`, 3 `1` |
//! | Decimal | a Boolean sign, the integral part as an Unsigned Integer, then the fraction's digits **reversed** as an Unsigned Integer (3.05 → fraction digits `05` → reversed `50` → 50), so leading zeros survive; trailing zeros of the fraction are lost (3.50 reads back as 3.5) |
//! | Float | the mantissa as an Integer, then the exponent as an Integer |
//! | Binary | the length in octets as an Unsigned Integer, then the octets |
//! | String | the length in characters as an Unsigned Integer, then each character as an Unsigned Integer code point; or, for a restricted character set, each character as an n-bit index (below) |
//! | Date-Time | the components of its kind (below) |
//! | List | the number of items as an Unsigned Integer, then each item; a String item goes through the string table like a whole value (§7.3.3), as EXIficient codes it |
//! | Enumeration | an n-bit ordinal, `n = width(number of values)`, in the type's value order |
//!
//! # Date-time components
//!
//! | Component | Representation |
//! |---|---|
//! | Year | Integer, the year minus 2000 |
//! | MonthDay | 9-bit `month × 32 + day` (month 0 for `GDay`, day 0 for `GYearMonth` and `GMonth`) |
//! | Time | 17-bit `((hour × 64) + minute) × 64 + second` |
//! | FractionalSecs | a presence Boolean, then the fraction's digits reversed as an Unsigned Integer |
//! | TimeZone | a presence Boolean, then 11-bit `hours × 64 + minutes + 896`, where the offset is `hours:minutes` and both carry its sign |
//!
//! | Kind | Components, in order |
//! |---|---|
//! | `GYear` | Year, TimeZone |
//! | `GYearMonth`, `Date` | Year, MonthDay, TimeZone |
//! | `DateTime` | Year, MonthDay, Time, FractionalSecs, TimeZone |
//! | `GMonth`, `GMonthDay`, `GDay` | MonthDay, TimeZone |
//! | `Time` | Time, FractionalSecs, TimeZone |
//!
//! # Restricted character sets
//!
//! A string type whose pattern allows fewer than 256 characters uses
//! that set, sorted by code point, with `N` members. Each character is
//! an n-bit value, `n = width(N + 1)`: its index in the set, or `N`
//! followed by the character's code point as an Unsigned Integer
//! when it is outside the set.
//!
//! # Sizes readers must accept
//!
//! Readers accept Unsigned Integers of up to
//! `Limits::max_integer_octets` octets, and more octets than a value
//! needs (`80 00` is 0). Readers must handle every value below 2^31;
//! libexi handles every value of 64 bits, and larger Integers as
//! decimal digits (`read_uint_big`, `read_int_big`). Writers always
//! write the fewest octets.

mod big;
mod datetime;
mod integer;
mod number;
mod string;

use alloc::string::String;

use crate::coding::width;
use crate::coding::{Channel, Decoder, Encoder};
use crate::value::{DateTime, DateTimeKind, Decimal, Float};
use crate::{Error, ErrorKind, Result};
use alloc::vec::Vec;

pub use big::{read_int_big, read_uint_big, write_uint_digits};
pub(crate) use big::{
    read_int_or_big, read_uint_or_big, write_integer_digits,
};
pub use datetime::{read_datetime, write_datetime};
pub use integer::{
    read_bounded, read_int, read_uint, write_bounded, write_int, write_uint,
};
use number::{fraction_fits, reverse_digits, unreverse};
pub use number::{read_decimal, read_float, write_decimal, write_float};
pub use string::{
    read_binary_len, read_chars, read_restricted_chars, write_binary,
    write_chars, write_restricted_chars, write_string,
};

/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::{ByteEncoder, ByteDecoder}, datatypes::*};
/// let mut e = ByteEncoder::new(Vec::new());
/// write_bool(&mut e, S, false)?;
/// write_bool(&mut e, S, true)?;
/// let bytes = e.into_sink();
/// assert_eq!(bytes, [0, 1]);
/// let mut d = ByteDecoder::new(&bytes, &[]);
/// assert!(!read_bool(&mut d, S)?);
/// assert!(read_bool(&mut d, S)?);
/// # Ok::<(), exi::Error>(())
/// ```
pub fn write_bool<E: Encoder>(e: &mut E, ch: Channel, v: bool) -> Result<()> {
    e.nbit(ch, v as u32, 1)
}

/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteDecoder, datatypes::read_bool};
/// let mut d = ByteDecoder::new(&[0, 1], &[]);
/// assert_eq!((read_bool(&mut d, S)?, read_bool(&mut d, S)?), (false, true));
/// # Ok::<(), exi::Error>(())
/// ```
pub fn read_bool<D: Decoder>(d: &mut D, ch: Channel) -> Result<bool> {
    Ok(d.nbit(ch, 1)? == 1)
}

/// A Boolean of a type with a pattern facet: `digit` selects the forms
/// `0`/`1` over `false`/`true`.
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::{ByteEncoder, ByteDecoder}, datatypes::*};
/// let mut e = ByteEncoder::new(Vec::new());
/// for (v, digit) in [(false, false), (false, true), (true, false), (true, true)] {
///     write_bool_pattern(&mut e, S, v, digit)?;
/// }
/// let bytes = e.into_sink();
/// assert_eq!(bytes, [0, 1, 2, 3]);
/// let mut d = ByteDecoder::new(&bytes, &[]);
/// assert_eq!(read_bool_pattern(&mut d, S)?, (false, false));
/// assert_eq!(read_bool_pattern(&mut d, S)?, (false, true));
/// # Ok::<(), exi::Error>(())
/// ```
pub fn write_bool_pattern<E: Encoder>(
    e: &mut E,
    ch: Channel,
    v: bool,
    digit: bool,
) -> Result<()> {
    e.nbit(ch, (v as u32) * 2 + digit as u32, 2)
}

/// Returns `(value, digit)`.
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteDecoder, datatypes::read_bool_pattern};
/// let mut d = ByteDecoder::new(&[2, 3], &[]);
/// assert_eq!(read_bool_pattern(&mut d, S)?, (true, false));
/// assert_eq!(read_bool_pattern(&mut d, S)?, (true, true));
/// # Ok::<(), exi::Error>(())
/// ```
pub fn read_bool_pattern<D: Decoder>(
    d: &mut D,
    ch: Channel,
) -> Result<(bool, bool)> {
    let x = d.nbit(ch, 2)?;
    Ok((x >= 2, x % 2 == 1))
}

/// An enumeration ordinal among `count` values.
///
/// # Errors
///
/// `ErrorKind::Internal` when `ordinal ≥ count`.
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::{ByteEncoder, ByteDecoder}, datatypes::*};
/// let mut e = ByteEncoder::new(Vec::new());
/// write_enum(&mut e, S, 0, 1)?;                               // 1 value: 0 bits
/// write_enum(&mut e, S, 2, 3)?;                               // 3 values: width(3) = 2 bits
/// let bytes = e.into_sink();
/// assert_eq!(bytes, [0x02]);
/// let mut d = ByteDecoder::new(&bytes, &[]);
/// assert_eq!((read_enum(&mut d, S, 1)?, read_enum(&mut d, S, 3)?), (0, 2));
/// assert_eq!(write_enum(&mut ByteEncoder::new(Vec::new()), S, 3, 3).unwrap_err().kind(), exi::ErrorKind::Internal);
/// # Ok::<(), exi::Error>(())
/// ```
pub fn write_enum<E: Encoder>(
    e: &mut E,
    ch: Channel,
    ordinal: u32,
    count: u32,
) -> Result<()> {
    if ordinal >= count {
        return Err(err(
            ErrorKind::Internal,
            "enumeration ordinal out of range",
        ));
    }
    e.nbit(ch, ordinal, width(count))
}

/// # Errors
///
/// `ErrorKind::Grammar` when the ordinal read is `≥ count`.
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteDecoder, datatypes::read_enum};
/// assert_eq!(read_enum(&mut ByteDecoder::new(&[0x02], &[]), S, 3)?, 2);
/// assert_eq!(read_enum(&mut ByteDecoder::new(&[0x03], &[]), S, 3).unwrap_err().kind(), exi::ErrorKind::Grammar);
/// # Ok::<(), exi::Error>(())
/// ```
pub fn read_enum<D: Decoder>(
    d: &mut D,
    ch: Channel,
    count: u32,
) -> Result<u32> {
    let x = d.nbit(ch, width(count))?;
    if x >= count {
        return Err(err(
            ErrorKind::Grammar,
            "enumeration ordinal out of range",
        ));
    }
    Ok(x)
}

/// Writes an event code. Each part is `(value, count)`: the part's
/// value and how many alternatives exist at that level, given the parts
/// before it. A part takes `width(count)` bits, so a level with one
/// alternative takes none.
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteEncoder, datatypes::write_event_code};
/// let enc = |parts: &[(u32, u32)]| { let mut e = ByteEncoder::new(Vec::new()); write_event_code(&mut e, parts).map(|_| e.into_sink()) };
/// assert_eq!(enc(&[(0, 1)])?, Vec::<u8>::new());             // one alternative: no octets
/// assert_eq!(enc(&[(2, 4)])?, [0x02]);
/// assert_eq!(enc(&[(0, 1), (3, 4)])?, [0x03]);                // 0.3: first part takes nothing
/// assert_eq!(enc(&[(1, 2), (1, 2), (0, 2)])?, [0x01, 0x01, 0x00]);
/// assert_eq!(enc(&[(4, 4)]).unwrap_err().kind(), exi::ErrorKind::Internal);
/// assert_eq!(enc(&[]).unwrap_err().kind(), exi::ErrorKind::Internal);   // 1 to 3 parts
/// # Ok::<(), exi::Error>(())
/// ```
pub fn write_event_code<E: Encoder>(
    e: &mut E,
    parts: &[(u32, u32)],
) -> Result<()> {
    if parts.is_empty()
        || parts.len() > 3
        || parts.iter().any(|&(v, c)| v >= c)
    {
        return Err(err(ErrorKind::Internal, "malformed event code"));
    }
    for &(v, c) in parts {
        e.nbit(Channel::Structure, v, width(c))?;
    }
    Ok(())
}

/// Reads one part of an event code among `count` alternatives.
///
/// # Errors
///
/// `ErrorKind::Grammar` when the value read is `≥ count`.
///
/// ```
/// use exi::coding::{byte_aligned::ByteDecoder, datatypes::read_code_part};
/// let mut d = ByteDecoder::new(&[0x02, 0x03], &[]);
/// assert_eq!(read_code_part(&mut d, 1)?, 0);                  // 0 bits consumed
/// assert_eq!(read_code_part(&mut d, 3)?, 2);
/// assert_eq!(read_code_part(&mut d, 3).unwrap_err().kind(), exi::ErrorKind::Grammar);
/// # Ok::<(), exi::Error>(())
/// ```
pub fn read_code_part<D: Decoder>(d: &mut D, count: u32) -> Result<u32> {
    let x = d.nbit(Channel::Structure, width(count))?;
    if x >= count {
        return Err(err(ErrorKind::Grammar, "event code part out of range"));
    }
    Ok(x)
}

fn err(kind: ErrorKind, detail: &'static str) -> Error {
    Error::new(kind, detail)
}
