// src/coding/datatypes/string.rs
//
// Strings and binary values
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Strings, restricted character sets and Binary (EXI §7.1.1,
//! §7.1.10).

use super::*;

/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteEncoder, datatypes::write_binary};
/// let mut e = ByteEncoder::new(Vec::new());
/// write_binary(&mut e, S, b"hi")?;
/// write_binary(&mut e, S, b"")?;
/// assert_eq!(e.into_sink(), [0x02, b'h', b'i', 0x00]);
/// # Ok::<(), exi::Error>(())
/// ```
pub fn write_binary<E: Encoder>(
    e: &mut E,
    ch: Channel,
    data: &[u8],
) -> Result<()> {
    write_uint(e, ch, data.len() as u64)?;
    e.octets(ch, data)
}

/// Reads a binary value's length. The caller then reads that many
/// octets with [`Decoder::octets`], in pieces if needed.
///
/// # Errors
///
/// `ErrorKind::Limit` when the length exceeds `max_bytes`.
///
/// ```
/// use exi::coding::{Channel::Structure as S, Decoder, byte_aligned::ByteDecoder, datatypes::read_binary_len};
/// let mut d = ByteDecoder::new(&[0x02, b'h', b'i'], &[]);
/// let n = read_binary_len(&mut d, S, 64, 10)?;
/// let mut buf = vec![0u8; n as usize];
/// d.octets(S, &mut buf)?;
/// assert_eq!(buf, b"hi");
/// assert_eq!(read_binary_len(&mut ByteDecoder::new(&[0x0B], &[]), S, 64, 10).unwrap_err().kind(), exi::ErrorKind::Limit);
/// # Ok::<(), exi::Error>(())
/// ```
pub fn read_binary_len<D: Decoder>(
    d: &mut D,
    ch: Channel,
    max_octets: u32,
    max_bytes: u64,
) -> Result<u64> {
    let n = read_uint(d, ch, max_octets)?;
    if n > max_bytes {
        return Err(err(
            ErrorKind::Limit,
            "binary value longer than max_binary_bytes",
        ));
    }
    Ok(n)
}

/// Writes the characters of `s` (no length) as code points.
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteEncoder, datatypes::write_chars};
/// let mut e = ByteEncoder::new(Vec::new());
/// write_chars(&mut e, S, "aé")?;
/// assert_eq!(e.into_sink(), [0x61, 0xE9, 0x01]);
/// // The same in bit-packed coding, one bit in:
/// use exi::coding::{Encoder, bits::BitEncoder};
/// let mut b = BitEncoder::new(Vec::new());
/// b.nbit(S, 1, 1)?;
/// write_chars(&mut b, S, "aé")?;
/// assert_eq!(b.into_sink(), [0xB0, 0xF4, 0x80, 0x80]);
/// # Ok::<(), exi::Error>(())
/// ```
pub fn write_chars<E: Encoder>(e: &mut E, ch: Channel, s: &str) -> Result<()> {
    // An ASCII character's Unsigned Integer is one 8-bit group equal to
    // the character, which is what `octets` writes in every coding, so
    // runs of ASCII go out as octets.
    let mut rest = s;
    while !rest.is_empty() {
        let n = rest.bytes().take_while(u8::is_ascii).count();
        if n > 0 {
            e.octets(ch, &rest.as_bytes()[..n])?;
            rest = &rest[n..];
        }
        let mut chars = rest.chars();
        if let Some(c) = chars.next() {
            write_uint(e, ch, c as u64)?;
            rest = chars.as_str();
        }
    }
    Ok(())
}

/// Writes a String: its length in characters, then its characters.
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteEncoder, datatypes::write_string};
/// let enc = |s: &str| { let mut e = ByteEncoder::new(Vec::new()); write_string(&mut e, S, s).unwrap(); e.into_sink() };
/// assert_eq!(enc(""), [0x00]);
/// assert_eq!(enc("hi"), [0x02, b'h', b'i']);
/// assert_eq!(enc("é"), [0x01, 0xE9, 0x01]);                  // U+00E9: two octets
/// assert_eq!(enc("a😀"), [0x02, 0x61, 0x80, 0xEC, 0x07]);   // U+1F600: three octets
/// ```
pub fn write_string<E: Encoder>(
    e: &mut E,
    ch: Channel,
    s: &str,
) -> Result<()> {
    write_uint(e, ch, s.chars().count() as u64)?;
    write_chars(e, ch, s)
}

/// Reads `n` characters and appends them to `out` as UTF-8.
///
/// In byte-aligned coding a code point below 128 is one octet equal to
/// its ASCII byte, so a run of such octets is copied to `out` at once
/// (`ByteDecoder::peek_contiguous`), eight at a time; other characters
/// take the general path.
///
/// # Errors
///
/// `ErrorKind::Value` for a code point that is not a Unicode scalar
/// value (above `0x10FFFF`, or a surrogate `0xD800`–`0xDFFF`);
/// `ErrorKind::Truncated` when input ends, with the characters read so
/// far left in `out`, so a caller can continue after more input.
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteDecoder, datatypes::read_chars};
/// let mut out = String::new();
/// read_chars(&mut ByteDecoder::new(&[0x61, 0x80, 0xEC, 0x07], &[]), S, 2, &mut out)?;
/// assert_eq!(out, "a😀");
/// let surrogate = [0x80, 0xB0, 0x03];                         // 0xD800
/// let err = read_chars(&mut ByteDecoder::new(&surrogate, &[]), S, 1, &mut String::new()).unwrap_err();
/// assert_eq!(err.kind(), exi::ErrorKind::Value);
/// let mut part = String::new();
/// let err = read_chars(&mut ByteDecoder::new(b"ab", &[]), S, 3, &mut part).unwrap_err();
/// assert_eq!((err.kind(), part.as_str()), (exi::ErrorKind::Truncated, "ab"));
/// # Ok::<(), exi::Error>(())
/// ```
pub fn read_chars<D: Decoder>(
    d: &mut D,
    ch: Channel,
    n: u64,
    out: &mut String,
) -> Result<()> {
    let mut left = n;
    while left > 0 {
        let fast =
            d.take_ascii(ch, left.min(usize::MAX as u64) as usize, out) as u64;
        left -= fast;
        if left == 0 {
            break;
        }
        out.push(read_code_point(d, ch)?);
        left -= 1;
    }
    Ok(())
}

/// One character as an Unsigned Integer code point.
fn read_code_point<D: Decoder>(d: &mut D, ch: Channel) -> Result<char> {
    // A code point needs at most 3 octets; 4 allows a redundant one.
    let cp = read_uint(d, ch, 4)?;
    u32::try_from(cp).ok().and_then(char::from_u32).ok_or_else(|| {
        err(ErrorKind::Value, "code point is not a Unicode scalar value")
    })
}

/// Writes the characters of `s` with a restricted character set (module
/// documentation). `set` is sorted by code point, without duplicates,
/// with 1 to 255 members.
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::{ByteEncoder, ByteDecoder}, datatypes::*};
/// let digits: Vec<char> = ('0'..='9').collect();             // 10 members: width(11) = 4 bits
/// let mut e = ByteEncoder::new(Vec::new());
/// write_restricted_chars(&mut e, S, "12x", &digits)?;
/// let bytes = e.into_sink();
/// assert_eq!(bytes, [0x01, 0x02, 0x0A, 0x78]);               // 'x' is outside: 10, then U+0078
/// let mut out = String::new();
/// read_restricted_chars(&mut ByteDecoder::new(&bytes, &[]), S, 3, &digits, &mut out)?;
/// assert_eq!(out, "12x");
/// let bad = read_restricted_chars(&mut ByteDecoder::new(&[0x0B], &[]), S, 1, &digits, &mut String::new());
/// assert_eq!(bad.unwrap_err().kind(), exi::ErrorKind::Grammar);   // index 11 > N
/// # Ok::<(), exi::Error>(())
/// ```
pub fn write_restricted_chars<E: Encoder>(
    e: &mut E,
    ch: Channel,
    s: &str,
    set: &[char],
) -> Result<()> {
    debug_assert!(
        !set.is_empty()
            && set.len() <= 255
            && set.windows(2).all(|w| w[0] < w[1])
    );
    let n = set.len() as u32;
    let w = width(n + 1);
    for c in s.chars() {
        match set.binary_search(&c) {
            Ok(i) => e.nbit(ch, i as u32, w)?,
            Err(_) => {
                e.nbit(ch, n, w)?;
                write_uint(e, ch, c as u64)?;
            }
        }
    }
    Ok(())
}

/// # Errors
///
/// `ErrorKind::Grammar` for an index above `N`; otherwise as
/// [`read_chars`].
///
/// ```
/// use exi::coding::{Channel::Structure as S, byte_aligned::ByteDecoder, datatypes::read_restricted_chars};
/// let digits: Vec<char> = ('0'..='9').collect();
/// let mut out = String::new();
/// read_restricted_chars(&mut ByteDecoder::new(&[0x01, 0x0A, 0x78], &[]), S, 2, &digits, &mut out)?;
/// assert_eq!(out, "1x");
/// assert_eq!(read_restricted_chars(&mut ByteDecoder::new(&[0x0B], &[]), S, 1, &digits, &mut String::new()).unwrap_err().kind(), exi::ErrorKind::Grammar);
/// # Ok::<(), exi::Error>(())
/// ```
pub fn read_restricted_chars<D: Decoder>(
    d: &mut D,
    ch: Channel,
    n: u64,
    set: &[char],
    out: &mut String,
) -> Result<()> {
    let size = set.len() as u32;
    let w = width(size + 1);
    for _ in 0..n {
        let x = d.nbit(ch, w)?;
        if x < size {
            out.push(set[x as usize]);
        } else if x == size {
            out.push(read_code_point(d, ch)?);
        } else {
            return Err(err(
                ErrorKind::Grammar,
                "restricted character index out of range",
            ));
        }
    }
    Ok(())
}
