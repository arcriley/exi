// src/reader/input.rs
//
// EXI input buffering and frame boundaries
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use alloc::vec::Vec;

use super::{Reader, Sequence};
use crate::error::Position;
use crate::input::InputRing;

/// Input that did not fit the ring: a buffer read from `pos`. Taking
/// octets from the front moves `pos`; the buffer is compacted only when
/// most of it has been read, so reading a long spilled input stays
/// linear.
#[derive(Default)]
pub(super) struct Spill {
    buf: Vec<u8>,
    pos: usize,
}

impl Spill {
    pub(super) fn data(&self) -> &[u8] {
        &self.buf[self.pos..]
    }
    pub(super) fn len(&self) -> usize {
        self.buf.len() - self.pos
    }
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub(super) fn extend(&mut self, d: &[u8]) {
        self.buf.extend_from_slice(d);
    }
    fn consume(&mut self, n: usize) {
        self.pos += n;
        if self.pos == self.buf.len() {
            self.buf.clear();
            self.pos = 0;
        } else if self.pos >= 1 << 16 && self.pos * 2 >= self.buf.len() {
            self.buf.drain(..self.pos);
            self.pos = 0;
        }
    }
    pub(super) fn clear(&mut self) {
        self.buf.clear();
        self.pos = 0;
    }
}

/// The octets a decode sees: `n` octets of the input (the ring, or the
/// spill buffer), or with compression the unread part of the inflated
/// stream `z`.
pub(super) fn input_view<'a, const N: usize>(
    ring: &'a InputRing<N>,
    spill: &'a [u8],
    spilling: bool,
    z: Option<&'a [u8]>,
    n: usize,
) -> (&'a [u8], &'a [u8]) {
    if let Some(z) = z {
        return (z, &[]);
    }
    let (a, b) = if spilling { (spill, &[][..]) } else { ring.filled() };
    if n <= a.len() { (&a[..n], &[]) } else { (a, &b[..n - a.len()]) }
}

impl<'g, const N: usize> Reader<'g, N> {
    /// The most input one incomplete event may hold (module docs): the
    /// longest string value in UTF-8, or the longest binary value, with
    /// room for the event's code and names.
    pub(super) fn spill_cap(&self) -> usize {
        let l = &self.cfg.limits;
        (l.get_max_value_chars() as usize)
            .saturating_mul(4)
            .max(l.get_max_binary_bytes() as usize)
            .saturating_add(1 << 16)
    }

    fn input(&self) -> (&[u8], &[u8]) {
        if self.spilling {
            (self.spill.data(), &[])
        } else {
            self.ring.filled()
        }
    }

    pub(super) fn available(&self) -> usize {
        if self.spilling { self.spill.len() } else { self.ring.len() }
    }

    pub(super) fn consume(&mut self, n: usize) {
        if self.spilling {
            self.spill.consume(n);
            if self.spill.is_empty() {
                self.spilling = false;
            }
        } else {
            self.ring.consume(n);
        }
        self.pos += n as u64;
    }

    pub(super) fn position_now(&self) -> Position {
        Position {
            byte: self.pos,
            bit: self.bit,
            event: self.events,
            line: 0,
            column: 0,
        }
    }

    /// Consumes the input used by an event or value.
    pub(super) fn advance_input(&mut self, used_bits: u64, inflated: bool) {
        let octets = (used_bits / 8) as usize;
        if inflated {
            #[cfg(feature = "compression")]
            {
                self.block
                    .as_mut()
                    .expect("inflated implies a block")
                    .z
                    .pos += octets;
                return;
            }
        }
        self.consume(octets);
        self.bit = (used_bits % 8) as u8;
    }

    /// How much input the next decode may see: up to the end of the
    /// current frame with `Frames`; `None` means "wait for more"
    /// (frames only).
    pub(super) fn limit(&self) -> Option<(usize, bool)> {
        let avail = self.available();
        if self.cfg.sequence != Sequence::Frames {
            return Some((avail, self.ended));
        }
        match self.frame_ends.front() {
            Some(&end) => Some((((end - self.pos) as usize).min(avail), true)),
            None if self.ended => Some((avail, true)),
            None => None,
        }
    }

    pub(super) fn limited(&self, n: usize) -> (&[u8], &[u8]) {
        let (a, b) = self.input();
        if n <= a.len() { (&a[..n], &[]) } else { (a, &b[..n - a.len()]) }
    }

    pub(super) fn spill_if_full(&mut self) {
        if self.ring.free() == 0 {
            self.spill_now();
        }
    }

    /// Ring full while an event is incomplete: move the input to the
    /// spill buffer.
    fn spill_now(&mut self) {
        if !self.spilling {
            let (a, b) = self.ring.filled();
            self.spill.clear();
            self.spill.extend(a);
            self.spill.extend(b);
            self.ring.clear();
            self.spilling = true;
        }
    }
}
