// src/coding/mod.rs
//
// Coding interfaces and octet sinks
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! # Layers
//!
//! | Layer | Type | Job |
//! |---|---|---|
//! | Sink | [`Sink`] | where finished octets go: a `Vec<u8>`, a fixed slice, a socket |
//! | Coder | [`Encoder`] / [`Decoder`] | how n-bit values and octets are laid out: bit-packed or byte-aligned |
//! | Datatypes | [`datatypes`] | how each EXI datatype is written with a coder |
//! | Names and strings | Internal | how names and string values are written, using the session's string tables |
//!
//! The reader and writer use only the [`Encoder`] and [`Decoder`]
//! traits, so a coding is replaced without changing them. The coders:
//!
//! | Coder | Used for |
//! |---|---|
//! | [`bits::BitEncoder`], [`bits::BitDecoder`] | the header and its options document, which are always bit-packed; bit-packed bodies (feature `bit-packed`) |
//! | [`byte_aligned::ByteEncoder`], [`byte_aligned::ByteDecoder`] | byte-aligned bodies; each channel of pre-compression and compression (feature `compression`) |
//!
//! # Channels
//!
//! Every coder call names a [`Channel`]. Pre-compression sends the
//! structure of a stream (event codes, names, namespace declarations,
//! comments, and the values of `xsi:type` and a typed `xsi:nil`) and
//! the values of each element or attribute name in separate
//! channels, so that similar values sit together (EXI §9.2). Attribute
//! values and character content go to `Channel::Value(name)`, where
//! `name` is the attribute's name or the enclosing element's name;
//! everything else goes to `Channel::Structure`. The bit-packed and
//! byte-aligned coders ignore the channel. With pre-compression and
//! compression the writer holds each block's values and writes them
//! channel by channel when the block ends, and the reader reads a
//! block's structure before its values.
//!
//! # n-bit unsigned integers
//!
//! An n-bit unsigned integer (`0 ≤ value < 2^n`, `n ≤ 32`) is the
//! primitive everything else is built from:
//!
//! | Coding | Layout of an n-bit value |
//! |---|---|
//! | bit-packed | exactly `n` bits, most significant first, packed into octets from their most significant bit |
//! | byte-aligned, pre-compression, compression | `ceil(n / 8)` octets, least significant octet first; `n = 0` takes no octets |
//!
//! # Input ends inside a value
//!
//! Decoders return `ErrorKind::Truncated` when their input ends before
//! a value does. The reader rewinds to the start of the event and
//! reports `Step::NeedInput`, unless input has been ended with
//! `end_input`, when the error stands.

use alloc::vec::Vec;

use crate::{Error, ErrorKind, NameId, Result};

pub mod bits;
#[cfg(feature = "compression")]
pub(crate) mod block;
pub(crate) mod body;
pub mod byte_aligned;
pub mod datatypes;
pub(crate) mod names;

fn check_width(width: u8) -> Result<()> {
    if width > 32 {
        return Err(Error::new(ErrorKind::Internal, "n-bit width above 32"));
    }
    Ok(())
}

fn check_nbit(value: u32, width: u8) -> Result<()> {
    check_width(width)?;
    if width < 32 && (value >> width) != 0 {
        return Err(Error::new(
            ErrorKind::Internal,
            "n-bit value does not fit its width",
        ));
    }
    Ok(())
}

/// Input in two parts read as one: the two halves of a ring buffer's
/// filled region, or one slice and an empty one.
#[derive(Clone, Copy)]
struct Split<'a> {
    first: &'a [u8],
    second: &'a [u8],
}

impl<'a> Split<'a> {
    fn len(&self) -> usize {
        self.first.len() + self.second.len()
    }

    /// The octet at `i`.
    fn at(&self, i: usize) -> u8 {
        match self.first.get(i) {
            Some(&b) => b,
            None => self.second[i - self.first.len()],
        }
    }

    /// The octets from `i` that are contiguous in memory: the rest of
    /// the part `i` is in. `None` past the end.
    fn tail(&self, i: usize) -> Option<&'a [u8]> {
        match self.first.get(i..) {
            Some(t) if !t.is_empty() => Some(t),
            _ => self.second.get(i - self.first.len()..),
        }
    }

    /// Fills `out` from octet `pos` on. The caller has checked that the
    /// input is long enough.
    fn copy(&self, pos: usize, out: &mut [u8]) {
        let (a, b) = if pos < self.first.len() {
            let n = (self.first.len() - pos).min(out.len());
            (&self.first[pos..pos + n], &self.second[..out.len() - n])
        } else {
            let p = pos - self.first.len();
            (&[][..], &self.second[p..p + out.len()])
        };
        out[..a.len()].copy_from_slice(a);
        out[a.len()..].copy_from_slice(b);
    }
}

/// Where encoded octets go.
///
/// Implemented for `Vec<u8>` (grows without limit), [`SliceSink`] (a
/// fixed buffer) and `&mut S` for any sink `S`.
///
/// ```
/// use exi::coding::Sink;
/// /// Counts octets and keeps none.
/// struct Count(usize);
/// impl Sink for Count {
///     fn write(&mut self, octets: &[u8]) -> exi::Result<()> {
///         self.0 += octets.len();
///         Ok(())
///     }
/// }
/// let mut sink = Count(0);
/// sink.write(b"abc")?;
/// assert_eq!(sink.0, 3);
/// # Ok::<(), exi::Error>(())
/// ```
pub trait Sink {
    /// Takes all of `octets`, or none of them.
    ///
    /// ```
    /// use exi::coding::Sink;
    /// let mut bytes = vec![1];
    /// Sink::write(&mut bytes, &[2, 3])?;
    /// assert_eq!(bytes, [1, 2, 3]);
    /// # Ok::<(), exi::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// `ErrorKind::BufferFull` when a fixed buffer has too little room;
    /// `ErrorKind::Io` for an I/O failure.
    fn write(&mut self, octets: &[u8]) -> Result<()>;
}

impl Sink for Vec<u8> {
    fn write(&mut self, octets: &[u8]) -> Result<()> {
        self.extend_from_slice(octets);
        Ok(())
    }
}

impl<S: Sink + ?Sized> Sink for &mut S {
    fn write(&mut self, octets: &[u8]) -> Result<()> {
        (**self).write(octets)
    }
}

/// A sink over a fixed buffer, for devices.
///
/// ```
/// use exi::coding::{Sink, SliceSink};
/// let mut buf = [0u8; 3];
/// let mut s = SliceSink::new(&mut buf);
/// s.write(&[1, 2])?;
/// assert_eq!(s.write(&[3, 4]).unwrap_err().kind(), exi::ErrorKind::BufferFull);
/// assert_eq!(s.written(), [1, 2]);                 // all or nothing
/// s.write(&[3])?;                                   // exactly full
/// s.write(&[])?;                                    // nothing always fits
/// assert_eq!((s.written(), s.remaining()), (&[1, 2, 3][..], 0));
/// # Ok::<(), exi::Error>(())
/// ```
pub struct SliceSink<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl<'a> SliceSink<'a> {
    /// Creates an empty sink over the buffer.
    ///
    /// ```
    /// use exi::coding::SliceSink;
    /// let mut buf = [0; 4];
    /// assert_eq!(SliceSink::new(&mut buf).remaining(), 4);
    /// ```
    pub fn new(buf: &'a mut [u8]) -> Self {
        SliceSink { buf, len: 0 }
    }
    /// Borrows the bytes written so far.
    ///
    /// ```
    /// use exi::coding::{Sink, SliceSink};
    /// let mut buf = [0; 4];
    /// let mut sink = SliceSink::new(&mut buf);
    /// sink.write(b"ab")?;
    /// assert_eq!(sink.written(), b"ab");
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn written(&self) -> &[u8] {
        &self.buf[..self.len]
    }
    /// Returns how many more bytes fit in the buffer.
    ///
    /// ```
    /// use exi::coding::{Sink, SliceSink};
    /// let mut buf = [0; 4];
    /// let mut sink = SliceSink::new(&mut buf);
    /// sink.write(b"ab")?;
    /// assert_eq!(sink.remaining(), 2);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn remaining(&self) -> usize {
        self.buf.len() - self.len
    }
    /// Forgets what was written, keeping the buffer.
    ///
    /// ```
    /// use exi::coding::{Sink, SliceSink};
    /// let mut buf = [0; 4];
    /// let mut sink = SliceSink::new(&mut buf);
    /// sink.write(b"ab")?;
    /// sink.clear();
    /// sink.write(b"c")?;
    /// assert_eq!(sink.written(), b"c");
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn clear(&mut self) {
        self.len = 0;
    }
}

impl Sink for SliceSink<'_> {
    fn write(&mut self, octets: &[u8]) -> Result<()> {
        if octets.len() > self.remaining() {
            return Err(Error::new(
                ErrorKind::BufferFull,
                "slice sink is full",
            ));
        }
        self.buf[self.len..self.len + octets.len()].copy_from_slice(octets);
        self.len += octets.len();
        Ok(())
    }
}

/// A sink over any `std::io::Write`. Errors become `ErrorKind::Io`.
///
/// ```
/// use exi::coding::{IoSink, Sink};
/// let mut sink = IoSink(std::io::Cursor::new([0u8; 2]));
/// sink.write(b"ab")?;
/// assert_eq!(sink.0.get_ref(), b"ab");
/// assert_eq!(sink.write(b"c").unwrap_err().kind(), exi::ErrorKind::Io);
/// # Ok::<(), exi::Error>(())
/// ```
#[cfg(feature = "std")]
pub struct IoSink<W: std::io::Write>(pub W);

#[cfg(feature = "std")]
impl<W: std::io::Write> Sink for IoSink<W> {
    fn write(&mut self, octets: &[u8]) -> Result<()> {
        self.0.write_all(octets).map_err(|_| {
            Error::new(ErrorKind::Io, "write to std::io::Write failed")
        })
    }
}

/// Which part of the stream a coder call belongs to (module
/// documentation).
///
/// ```
/// use exi::{NameId, coding::Channel};
/// let price = NameId { uri: 0, local: 1 };
/// assert_ne!(Channel::Structure, Channel::Value(price));
/// ```
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Channel {
    Structure,
    /// The values of one element or attribute name.
    Value(NameId),
}

/// Writes n-bit values and octets. Implemented by each coding.
///
/// ```
/// use exi::coding::{Channel::Structure, Encoder, byte_aligned::ByteEncoder};
/// /// Any coding: the caller picks the encoder.
/// fn flag<E: Encoder>(e: &mut E, on: bool) -> exi::Result<()> {
///     e.nbit(Structure, on as u32, 1)
/// }
/// let mut e = ByteEncoder::new(Vec::new());
/// flag(&mut e, true)?;
/// assert_eq!(e.into_sink(), [1]);
/// # Ok::<(), exi::Error>(())
/// ```
pub trait Encoder {
    /// Writes `value` as an n-bit unsigned integer of `width` bits
    /// (module documentation).
    ///
    /// ```
    /// use exi::coding::{Channel, Encoder, byte_aligned::ByteEncoder};
    /// let mut encoder = ByteEncoder::new(Vec::new());
    /// encoder.nbit(Channel::Structure, 5, 3)?;
    /// assert_eq!(encoder.into_sink(), [5]);
    /// # Ok::<(), exi::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// `ErrorKind::Internal` when `width > 32` or `value ≥ 2^width`: a
    /// bug in the caller. Sink errors pass through.
    fn nbit(&mut self, ch: Channel, value: u32, width: u8) -> Result<()>;

    /// Writes raw octets: the content of a binary value. In bit-packed
    /// coding each octet is 8 bits at the current bit position; in
    /// byte-aligned coding the octets as they are.
    ///
    /// ```
    /// use exi::coding::{Channel, Encoder, byte_aligned::ByteEncoder};
    /// let mut encoder = ByteEncoder::new(Vec::new());
    /// encoder.octets(Channel::Structure, b"ab")?;
    /// assert_eq!(encoder.into_sink(), b"ab");
    /// # Ok::<(), exi::Error>(())
    /// ```
    fn octets(&mut self, ch: Channel, data: &[u8]) -> Result<()>;

    /// Pads with zero bits to the next octet boundary. A no-op when
    /// already aligned, which byte-aligned coding always is.
    ///
    /// ```
    /// use exi::coding::{Channel, Encoder, byte_aligned::ByteEncoder};
    /// let mut encoder = ByteEncoder::new(Vec::new());
    /// encoder.nbit(Channel::Structure, 5, 3)?;
    /// encoder.align()?;
    /// assert_eq!(encoder.bit_position(), 8);
    /// # Ok::<(), exi::Error>(())
    /// ```
    fn align(&mut self) -> Result<()>;

    /// Bits written so far, padding included.
    ///
    /// ```
    /// use exi::coding::{Channel, Encoder, byte_aligned::ByteEncoder};
    /// let mut encoder = ByteEncoder::new(Vec::new());
    /// encoder.nbit(Channel::Structure, 5, 3)?;
    /// assert_eq!(encoder.bit_position(), 8);
    /// # Ok::<(), exi::Error>(())
    /// ```
    fn bit_position(&self) -> u64;

    /// Pushes every complete octet to the sink and returns how many
    /// bits are still held because they do not fill an octet (0–7;
    /// always 0 for byte-aligned coding).
    ///
    /// ```
    /// use exi::coding::{Channel, Encoder, byte_aligned::ByteEncoder};
    /// let mut encoder = ByteEncoder::new(Vec::new());
    /// encoder.nbit(Channel::Structure, 5, 3)?;
    /// assert_eq!(encoder.flush()?, 0);
    /// assert_eq!(encoder.into_sink(), [5]);
    /// # Ok::<(), exi::Error>(())
    /// ```
    fn flush(&mut self) -> Result<u8>;
}

/// Reads n-bit values and octets. Implemented by each coding.
///
/// ```
/// use exi::coding::{Channel::Structure, Decoder, byte_aligned::ByteDecoder};
/// fn flag<D: Decoder>(d: &mut D) -> exi::Result<bool> {
///     Ok(d.nbit(Structure, 1)? == 1)
/// }
/// assert!(flag(&mut ByteDecoder::new(&[1], &[]))?);
/// # Ok::<(), exi::Error>(())
/// ```
pub trait Decoder {
    /// Reads an n-bit unsigned integer of `width` bits (`width ≤ 32`).
    ///
    /// ```
    /// use exi::coding::{Channel, Decoder, byte_aligned::ByteDecoder};
    /// let mut decoder = ByteDecoder::new(&[5], &[]);
    /// assert_eq!(decoder.nbit(Channel::Structure, 3)?, 5);
    /// # Ok::<(), exi::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// `ErrorKind::Truncated` when the input ends first;
    /// `ErrorKind::Internal` when `width > 32`.
    fn nbit(&mut self, ch: Channel, width: u8) -> Result<u32>;

    /// Fills `out` with octets (binary content).
    ///
    /// ```
    /// use exi::coding::{Channel, Decoder, byte_aligned::ByteDecoder};
    /// let mut decoder = ByteDecoder::new(b"ab", &[]);
    /// let mut buf = [0; 2];
    /// decoder.octets(Channel::Structure, &mut buf)?;
    /// assert_eq!(&buf, b"ab");
    /// # Ok::<(), exi::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// `ErrorKind::Truncated` when the input ends first; nothing is
    /// consumed then.
    fn octets(&mut self, ch: Channel, out: &mut [u8]) -> Result<()>;

    /// Skips to the next octet boundary.
    ///
    /// ```
    /// use exi::coding::{Decoder, byte_aligned::ByteDecoder};
    /// let mut decoder = ByteDecoder::new(b"ab", &[]);
    /// decoder.align();
    /// assert_eq!(decoder.bit_position(), 0);
    /// ```
    fn align(&mut self);

    /// Bits read so far.
    ///
    /// ```
    /// use exi::coding::{Channel, Decoder, byte_aligned::ByteDecoder};
    /// let mut decoder = ByteDecoder::new(b"ab", &[]);
    /// decoder.nbit(Channel::Structure, 8)?;
    /// assert_eq!(decoder.bit_position(), 8);
    /// # Ok::<(), exi::Error>(())
    /// ```
    fn bit_position(&self) -> u64;

    /// The ASCII fast path for strings: consumes up to `max` octets
    /// below 128 that come next, appends them to `out` as characters,
    /// and returns how many. The default does nothing and returns 0.
    ///
    /// ```
    /// use exi::coding::{Channel, Decoder, byte_aligned::ByteDecoder};
    /// let mut decoder = ByteDecoder::new(b"abc", &[]);
    /// let mut text = String::new();
    /// assert_eq!(decoder.take_ascii(Channel::Structure, 2, &mut text), 2);
    /// assert_eq!(text, "ab");
    /// ```
    fn take_ascii(
        &mut self,
        ch: Channel,
        max: usize,
        out: &mut alloc::string::String,
    ) -> usize {
        let _ = (ch, max, out);
        0
    }
}

/// The number of bits an n-bit value needs to tell `count` alternatives
/// apart: `ceil(log2 count)`, and 0 when `count` is 0 or 1.
///
/// ```
/// use exi::coding::width;
/// assert_eq!([width(0), width(1), width(2), width(3), width(4), width(5)], [0, 0, 1, 2, 2, 3]);
/// assert_eq!((width(256), width(257)), (8, 9));
/// assert_eq!((width(1 << 31), width((1 << 31) + 1), width(u32::MAX)), (31, 32, 32));
/// ```
pub const fn width(count: u32) -> u8 {
    if count <= 1 { 0 } else { (32 - (count - 1).leading_zeros()) as u8 }
}
