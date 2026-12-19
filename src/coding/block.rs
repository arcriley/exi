// src/coding/block.rs
//
// Compression blocks
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! # Layout of a block
//!
//! A block is the fewest events that hold `blockSize` values; the last
//! block holds fewer. Its events are split into channels:
//!
//! | Channel | Holds |
//! |---|---|
//! | structure | every event code and every content item that is not a value; also the values of `xsi:type`, and of `xsi:nil` when it is a typed Boolean, because they choose the grammar |
//! | one per name | the values of the attributes of that name, or the character data of elements of that name, in document order |
//!
//! Value channels are ordered by where their first value occurs. The
//! block is laid out as streams:
//!
//! | Values in the block | Streams |
//! |---|---|
//! | at most 100 | one: the structure, then every value channel |
//! | more than 100 | the structure; then all channels with at most 100 values; then each channel with more than 100, alone |
//!
//! With compression each stream is a raw DEFLATE stream (RFC 1951);
//! with pre-compression the streams follow one another as they are.
//! Every part is byte-aligned.
//!
//! # Empty streams: EXIficient, not EXI §9.3
//!
//! EXI §9.3 says that a stream whose channels have no octets (values
//! that take no bits, such as an enumeration of one value) is not
//! written. EXIficient 1.0.7 writes such streams in a block of more
//! than 100 values, and cannot read a block without them. This
//! crate writes what EXIficient writes, so the two can read each other:
//!
//! | Stream | EXI §9.3 | EXIficient and this crate |
//! |---|---|---|
//! | a block of at most 100 values, with no octets (a last block of zero-bit EE and ED) | none | none |
//! | the structure of a larger block, with no octets | none | none (EXIficient not seen: no schema gave such a structure) |
//! | the channels of at most 100 values, with no octets | none | an empty DEFLATE stream, when there are such channels |
//! | a channel of more than 100 values, with no octets | none | an empty DEFLATE stream |
//!
//! The reader takes both: for channels whose values take no bits, it
//! takes the next stream when that stream is empty, and leaves it for
//! the next part when it is not.
//!
//! # String tables follow the channels
//!
//! Values are written, and the string tables updated, in the order of
//! the streams above, not document order. So the writer holds a block's
//! values until the block ends (`Deferred`), and the reader decodes a
//! block's structure before its values.

mod read;

use alloc::vec::Vec;

use crate::coding::byte_aligned::ByteEncoder;
use crate::coding::{Channel, Encoder, Sink};
use crate::engine::{self, Prepared};
use crate::tables::SessionTables;
use crate::{Error, ErrorKind, NameId, Result};

pub(crate) use read::{BlockRead, PendingValue};

/// The most values a channel may hold and still share a stream with
/// others.
pub(crate) const SMALL: usize = 100;

/// A value whose writing waits for the end of its block.
struct Deferred {
    name: NameId,
    value: Prepared<'static>,
    prefixes: bool,
}

/// The order of a block's value channels: indexes into the block's
/// values, grouped by channel, channels in stream order (small ones
/// first, each group by first value). `split` is the number of small
/// channels; with at most [`SMALL`] values in all, every channel counts
/// as small.
pub(crate) struct ChannelOrder {
    pub channels: Vec<(NameId, Vec<usize>)>,
    pub split: usize,
}

impl ChannelOrder {
    /// The order for values named `names`, in document order.
    pub fn new(names: impl Iterator<Item = NameId>) -> Self {
        let mut channels: Vec<(NameId, Vec<usize>)> = Vec::new();
        let mut index: hashbrown::HashMap<
            NameId,
            usize,
            rustc_hash::FxBuildHasher,
        > = Default::default();
        let mut total = 0;
        for (i, n) in names.enumerate() {
            let c = *index.entry(n).or_insert_with(|| {
                channels.push((n, Vec::new()));
                channels.len() - 1
            });
            channels[c].1.push(i);
            total += 1;
        }
        if total <= SMALL {
            let split = channels.len();
            return ChannelOrder { channels, split };
        }
        // A stable partition keeps first-value order within each group.
        let (small, large): (Vec<_>, Vec<_>) =
            channels.into_iter().partition(|(_, v)| v.len() <= SMALL);
        let split = small.len();
        let mut channels = small;
        channels.extend(large);
        ChannelOrder { channels, split }
    }
    /// The value indexes in the order they are coded.
    pub fn coded(&self) -> impl Iterator<Item = usize> + '_ {
        self.channels.iter().flat_map(|(_, v)| v.iter().copied())
    }
}

/// Writes a pre-compressed or compressed body. Structure goes to a
/// buffer as the events come; values wait in the block until it is full
/// or the document ends.
pub(crate) struct BlockEncoder<S: Sink> {
    sink: S,
    /// The DEFLATE level (0–9) with compression; `None` with
    /// pre-compression.
    level: Option<u32>,
    block_size: u32,
    structure: ByteEncoder<Vec<u8>>,
    values: Vec<Deferred>,
    /// Octets written to the sink so far.
    written: u64,
}

impl<S: Sink> BlockEncoder<S> {
    pub fn new(sink: S, block_size: u32, level: Option<u32>) -> Self {
        BlockEncoder {
            sink,
            level,
            block_size,
            structure: ByteEncoder::new(Vec::new()),
            values: Vec::new(),
            written: 0,
        }
    }
    pub fn sink(&self) -> &S {
        &self.sink
    }
    pub fn sink_mut(&mut self) -> &mut S {
        &mut self.sink
    }
    pub fn into_sink(self) -> S {
        self.sink
    }
    /// Holds a value for the end of the block; true when the block is
    /// now full and must be closed (after the event that carries the
    /// value is complete).
    pub fn defer(
        &mut self,
        name: NameId,
        value: Prepared,
        prefixes: bool,
    ) -> bool {
        self.values.push(Deferred {
            name,
            value: value.into_owned(),
            prefixes,
        });
        self.values.len() as u64 >= self.block_size as u64
    }
    /// Writes the block: its values in channel order, updating `t` in
    /// that order, then its streams. The next block starts empty.
    pub fn close(&mut self, t: &mut SessionTables<'_>) -> Result<()> {
        let order = ChannelOrder::new(self.values.iter().map(|d| d.name));
        let mut bufs: Vec<Vec<u8>> = Vec::with_capacity(order.channels.len());
        for (_, members) in &order.channels {
            let mut e = ByteEncoder::new(Vec::new());
            for &i in members {
                let d = &self.values[i];
                engine::emit_value(&mut e, t, d.name, &d.value, d.prefixes)?;
            }
            bufs.push(e.into_sink());
        }
        let structure = core::mem::take(self.structure.sink_mut());
        // A fresh encoder for the next block, as large as this one's
        // structure.
        self.structure = ByteEncoder::new(Vec::with_capacity(structure.len()));
        let total = self.values.len();
        self.values.clear();
        match self.level {
            None => {
                self.put(&structure)?;
                for b in &bufs {
                    self.put(b)?;
                }
            }
            Some(level) if total <= SMALL => {
                let mut all = structure;
                for b in &bufs {
                    all.extend_from_slice(b);
                }
                self.put_deflated(&all, level)?;
            }
            Some(level) => {
                self.put_deflated(&structure, level)?;
                // EXIficient's layout: a stream for the small channels
                // whenever there are any, and for each large channel,
                // even with no octets (see the module docs).
                if order.split > 0 {
                    let small: Vec<u8> = bufs[..order.split].concat();
                    self.put(&deflate(&small, level)?)?;
                }
                for b in &bufs[order.split..] {
                    self.put(&deflate(b, level)?)?;
                }
            }
        }
        Ok(())
    }
    fn put(&mut self, octets: &[u8]) -> Result<()> {
        self.sink.write(octets)?;
        self.written += octets.len() as u64;
        Ok(())
    }
    /// One DEFLATE stream of `octets`; nothing when they are empty (EXI
    /// §9.3).
    fn put_deflated(&mut self, octets: &[u8], level: u32) -> Result<()> {
        if octets.is_empty() {
            return Ok(());
        }
        let z = deflate(octets, level)?;
        self.put(&z)
    }
}

/// Structure: every call lands in the structure buffer, byte-aligned.
/// Values reach the encoder only through [`BlockEncoder::defer`]; the
/// values that belong to the structure (`xsi:type`, a typed `xsi:nil`)
/// are written directly and land here too.
impl<S: Sink> Encoder for BlockEncoder<S> {
    fn nbit(&mut self, _ch: Channel, value: u32, width: u8) -> Result<()> {
        self.structure.nbit(Channel::Structure, value, width)
    }
    fn octets(&mut self, _ch: Channel, data: &[u8]) -> Result<()> {
        self.structure.octets(Channel::Structure, data)
    }
    fn align(&mut self) -> Result<()> {
        Ok(())
    }
    fn bit_position(&self) -> u64 {
        8 * (self.written + self.structure.sink().len() as u64)
    }
    /// A block reaches the sink only when it closes.
    fn flush(&mut self) -> Result<u8> {
        Ok(0)
    }
}

/// `octets` as one raw DEFLATE stream.
pub(crate) fn deflate(octets: &[u8], level: u32) -> Result<Vec<u8>> {
    use std::io::Write;
    let mut z = flate2::write::DeflateEncoder::new(
        Vec::with_capacity(octets.len() / 2 + 64),
        flate2::Compression::new(level),
    );
    z.write_all(octets)
        .and_then(|()| z.finish())
        .map_err(|_| Error::new(ErrorKind::Internal, "DEFLATE failed"))
}
