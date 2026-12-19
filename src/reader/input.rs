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
    fn extend(&mut self, d: &[u8]) {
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
    /// Copies as much of `data` as fits into the ring and returns how
    /// much. The caller's buffer is free as soon as this returns; feed
    /// the rest after calling `next`.
    ///
    /// ```
    /// use exi::{Coding, EventSink, Header, Options, OwnedEvent, OwnedValue, Reader, ReaderConfig, Step, Writer, WriterConfig};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let text = "x".repeat(300);
    /// let mut w = Writer::new(Vec::new(), WriterConfig::new(byte.clone(), &grammars).header(Header::Bare { cookie: false }))?;
    /// w.start_element("a")?;
    /// w.text(text.as_str())?;
    /// w.end_element()?;
    /// w.end_document()?;
    /// let stream = w.into_sink();
    ///
    /// let mut r = Reader::<64>::new(ReaderConfig::new(&grammars).options(byte))?;
    /// let mut rest = &stream[..];
    /// let n = r.feed(rest);
    /// assert_eq!(n, 64);                                       // only the ring's worth
    /// rest = &rest[n..];
    /// let mut events = Vec::new();
    /// loop {
    ///     rest = &rest[r.feed(rest)..];
    ///     if rest.is_empty() { r.end_input(); }
    ///     match r.next()? {
    ///         Step::Event(e, _) => events.push(e.to_owned()),
    ///         Step::NeedInput => {}
    ///         Step::End => break,
    ///     }
    /// }
    /// assert_eq!(events[2], OwnedEvent::Characters(OwnedValue::Str(text.into())));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn feed(&mut self, data: &[u8]) -> usize {
        let n = if self.spilling {
            self.spill.extend(data);
            data.len()
        } else {
            self.ring.feed(data)
        };
        self.fed += n as u64;
        n
    }
    /// Contiguous free input space to read into directly. Call
    /// [`Self::commit`] with the number of bytes read.
    ///
    /// ```
    /// use exi::{Coding, Event, Options, Reader, ReaderConfig, Step};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let options = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let mut reader = Reader::<64>::new(ReaderConfig::new(&grammars).options(options.clone()))?;
    /// assert!(reader.options().is_none());
    /// let document = [0x80, 0x01, 0x02, b'a', 0x00];
    /// reader.buffer()[..document.len()].copy_from_slice(&document);
    /// reader.commit(document.len());
    /// reader.end_input();
    /// assert!(matches!(reader.next()?, Step::Event(Event::StartDocument, _)));
    /// assert_eq!(reader.options(), Some(&options));
    /// assert_eq!(reader.position().byte, 1);
    /// assert!(matches!(reader.next()?, Step::Event(Event::StartElement(_), _)));
    /// assert_eq!(reader.depth(), 1);
    /// assert!(matches!(reader.next()?, Step::Event(Event::EndElement(_), _)));
    /// assert_eq!(reader.depth(), 0);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn buffer(&mut self) -> &mut [u8] {
        self.ring.buffer()
    }
    /// Makes `n` octets written into `buffer()` visible to `next`.
    ///
    /// ```
    /// use exi::{Coding, Event, Options, Reader, ReaderConfig, Step};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let mut r = Reader::<64>::new(ReaderConfig::new(&grammars).options(byte))?;
    /// // <a/> in two pieces. Octets written but not committed are not read.
    /// r.buffer()[0] = 0x80;
    /// assert!(matches!(r.next()?, Step::NeedInput));
    /// r.commit(1);
    /// assert!(matches!(r.next()?, Step::Event(Event::StartDocument, _)));
    /// r.buffer()[..4].copy_from_slice(&[0x01, 0x02, b'a', 0x00]);
    /// r.commit(4);
    /// r.end_input();
    /// assert!(matches!(r.next()?, Step::Event(Event::StartElement(n), _) if n.local_name() == "a"));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn commit(&mut self, n: usize) {
        self.ring.commit(n);
        self.fed += n as u64;
        if self.spilling {
            let (a, b) = self.ring.filled();
            self.spill.extend(a);
            self.spill.extend(b);
            self.ring.clear();
        }
    }
    /// `Sequence::Frames`: the octets fed since the last call complete
    /// one frame.
    ///
    /// ```
    /// use exi::{Coding, Event, EventSink, Header, Options, Reader, ReaderConfig, Sequence, Step, Writer, WriterConfig};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let frag = Options::builder().coding(Coding::ByteAligned).fragment(true).build()?;
    /// let cfg = WriterConfig::new(frag.clone(), &grammars)
    ///     .header(Header::Bare { cookie: false })
    ///     .sequence(Sequence::Frames);
    /// let mut w = Writer::new(Vec::new(), cfg)?;
    /// let mut frames = Vec::new();
    /// for body in ["one", "two"] {
    ///     w.start_element("m")?;
    ///     w.text(body)?;
    ///     w.end_element()?;
    ///     frames.push(w.end_frame()?.to_vec());
    /// }
    ///
    /// let cfg = ReaderConfig::new(&grammars).options(frag).sequence(Sequence::Frames);
    /// let mut r: Reader = Reader::new(cfg)?;
    /// let mut texts = Vec::new();
    /// for f in &frames {
    ///     r.feed(f);
    ///     r.end_frame();
    ///     while let Step::Event(e, _) = r.next()? {           // to NeedInput
    ///         if let Event::Characters(v) = e { texts.push(v.as_str().unwrap().to_owned()); }
    ///     }
    /// }
    /// r.end_input();
    /// assert!(matches!(r.next()?, Step::End));                 // no ED: a libexi convention
    /// assert_eq!(texts, ["one", "two"]);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn end_frame(&mut self) {
        self.frame_ends.push_back(self.fed);
    }
    /// No more input will come.
    ///
    /// ```
    /// use exi::{Coding, Event, Options, Reader, ReaderConfig, Step};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let mut r: Reader = Reader::new(ReaderConfig::new(&grammars).options(byte))?;
    /// r.feed(&[0x80, 0x01, 0x02, b'a', 0x00]);
    /// while let Step::Event(..) = r.next()? {}
    /// // After ED, `End` waits for the end of input.
    /// assert!(matches!(r.next()?, Step::NeedInput));
    /// r.end_input();
    /// assert!(matches!(r.next()?, Step::End));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn end_input(&mut self) {
        self.ended = true;
    }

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
