// src/coding/block/read.rs
//
// Reading blocks
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Reading: the values of a block, and DEFLATE.

use super::*;

/// One value of the block, waiting for its channel: where its event is
/// in the reader's queue, its channel's name, and how it is coded.
pub(crate) struct PendingValue {
    pub qi: usize,
    pub name: NameId,
    pub slot: engine::Slot,
}

/// What the reader knows of the block it is reading.
pub(crate) struct BlockRead {
    /// Compression: values come from inflated streams. Pre-compression:
    /// from the input.
    pub deflate: bool,
    pub block_size: u32,
    /// The structure has ended: values are being read.
    pub values_phase: bool,
    pub pending: Vec<PendingValue>,
    /// Indexes into `pending`, in the order the values are coded.
    pub order: Vec<usize>,
    /// Ranges of `order`, one per stream (compression).
    pub groups: Vec<core::ops::Range<usize>>,
    pub group: usize,
    pub next: usize,
    /// The current stream, inflated.
    pub z: Inflater,
    /// `z` holds the whole of the current stream.
    pub ready: bool,
    /// A stream has been started in `z` and is not complete yet.
    pub inflating: bool,
    /// The stream in `z` belongs to a part already read. A part with no
    /// octets has no stream (EXI §9.3), so a stream is claimed by the
    /// first part that has octets.
    pub claimed: bool,
    /// The block's values are in streams of their own (compression,
    /// more than 100 values).
    pub separate: bool,
    /// The group whose stream has been found.
    pub acquired: Option<usize>,
    /// The value of the event just decoded waits: its name and slot.
    pub last_deferred: Option<(NameId, engine::Slot)>,
}

impl BlockRead {
    pub fn new(deflate: bool, block_size: u32) -> Self {
        BlockRead {
            deflate,
            block_size,
            values_phase: false,
            pending: Vec::new(),
            order: Vec::new(),
            groups: Vec::new(),
            group: 0,
            next: 0,
            z: Inflater::new(),
            ready: false,
            inflating: false,
            claimed: false,
            separate: false,
            acquired: None,
            last_deferred: None,
        }
    }
    /// The block holds all its values, or the stream has ended: read
    /// the values next.
    pub fn end_structure(&mut self) {
        let order = ChannelOrder::new(self.pending.iter().map(|p| p.name));
        self.order = order.coded().collect();
        self.groups.clear();
        let total = self.order.len();
        // The structure claimed the stream it was read from if it took
        // octets of it.
        self.claimed = self.z.pos > 0;
        self.acquired = None;
        self.separate = self.deflate && total > SMALL;
        if !self.separate {
            // One run of values: after the structure in the same stream
            // (compression), or in the input (pre-compression).
            self.groups.push(0..total);
        } else {
            let small: usize = order.channels[..order.split]
                .iter()
                .map(|(_, v)| v.len())
                .sum();
            self.groups.push(0..small);
            let mut at = small;
            for (_, v) in &order.channels[order.split..] {
                self.groups.push(at..at + v.len());
                at += v.len();
            }
        }
        self.group = 0;
        self.next = 0;
        self.values_phase = true;
    }
    /// After the block's values: the next block starts with its
    /// structure.
    pub fn next_block(&mut self) {
        self.values_phase = false;
        self.pending.clear();
        self.order.clear();
        self.groups.clear();
        self.group = 0;
        self.next = 0;
        self.ready = false;
        self.inflating = false;
        self.claimed = false;
        self.separate = false;
        self.acquired = None;
        self.last_deferred = None;
    }
}

/// Inflates one raw DEFLATE stream at a time, as input arrives.
pub(crate) struct Inflater {
    pub(super) z: flate2::Decompress,
    /// The stream's octets so far; `pos` of them have been decoded.
    pub out: Vec<u8>,
    pub pos: usize,
}

impl Inflater {
    pub fn new() -> Self {
        Inflater { z: flate2::Decompress::new(false), out: Vec::new(), pos: 0 }
    }
    /// Starts a new stream, or an empty one.
    pub fn start(&mut self) {
        self.z.reset(false);
        self.out.clear();
        self.pos = 0;
    }
    /// Inflates from `input`; returns how many octets of it the stream
    /// used and whether the stream has ended.
    ///
    /// # Errors
    ///
    /// `ErrorKind::Grammar` for input that is not DEFLATE;
    /// `ErrorKind::Limit` when the stream inflates past `max_out`
    /// octets.
    pub fn feed(
        &mut self,
        input: &[u8],
        max_out: u64,
    ) -> Result<(usize, bool)> {
        let limit = || {
            Error::new(
                ErrorKind::Limit,
                "a DEFLATE stream inflates past max_block_bytes",
            )
        };
        // Room for one octet past the limit, so that reaching it is
        // seen.
        let cap = max_out.saturating_add(1).min(usize::MAX as u64) as usize;
        let mut used = 0;
        loop {
            if self.out.capacity() - self.out.len() < 4096 {
                let want = self
                    .out
                    .len()
                    .clamp(4096, 1 << 20)
                    .min(cap.saturating_sub(self.out.len()));
                if want == 0 {
                    return Err(limit());
                }
                self.out.reserve_exact(want);
            }
            let (in0, out0) = (self.z.total_in(), self.out.len());
            let status = self
                .z
                .decompress_vec(
                    &input[used..],
                    &mut self.out,
                    flate2::FlushDecompress::None,
                )
                .map_err(|_| {
                    Error::new(
                        ErrorKind::Grammar,
                        "a compressed stream is not valid DEFLATE",
                    )
                })?;
            used += (self.z.total_in() - in0) as usize;
            if self.out.len() as u64 > max_out {
                return Err(limit());
            }
            if status == flate2::Status::StreamEnd {
                return Ok((used, true));
            }
            let progress = self.z.total_in() != in0 || self.out.len() != out0;
            if used == input.len()
                && (!progress || self.out.len() < self.out.capacity())
            {
                // All input taken and the output not full: the stream
                // needs more input.
                return Ok((used, false));
            }
        }
    }
}
