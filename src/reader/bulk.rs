// src/reader/bulk.rs
//
// Decoding EXI events into a sink
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use super::{Reader, Sequence};
use crate::coding::Decoder;
use crate::coding::body::BodyDecoder;
use crate::engine::{self, Top, TryTables, err};
use crate::error::Position;
use crate::stream::{EventSink, Status, Step};
use crate::{ErrorKind, Result};

impl<'g, const N: usize> Reader<'g, N> {
    /// Feeds all of `data`, calls [`end_input`](Self::end_input), and
    /// sends every event to `sink` until `Step::End`.
    ///
    /// Handles inputs larger than the ring `N` by draining events as
    /// octets are fed. When `data` fits in the ring, `end_input` is
    /// marked before decoding begins.
    ///
    /// ```
    /// use exi::{Coding, EventSink, Header, Options, OwnedEvent, Reader, ReaderConfig, Writer, WriterConfig};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let text = "x".repeat(200);
    /// let mut w = Writer::new(Vec::new(), WriterConfig::new(byte.clone(), &grammars).header(Header::Bare { cookie: false }))?;
    /// w.start_element("a")?;
    /// w.text(text.as_str())?;
    /// w.end_element()?;
    /// w.end_document()?;
    /// let stream = w.into_sink();
    ///
    /// let mut r = Reader::<64>::new(ReaderConfig::new(&grammars).options(byte))?;
    /// let mut events: Vec<OwnedEvent> = Vec::new();
    /// r.decode_all(&stream, &mut events)?;
    /// assert_eq!(events.len(), 5);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn decode_all<K: EventSink + ?Sized>(
        &mut self,
        data: &[u8],
        sink: &mut K,
    ) -> Result<()> {
        let mut rest = data;
        while !rest.is_empty() {
            let n = self.feed(rest);
            rest = &rest[n..];
            if rest.is_empty() || self.drain(sink)? == Status::End {
                break;
            }
            if n == 0 && !self.spilling && self.ring.free() == 0 {
                break;
            }
        }
        self.end_input();
        match self.drain(sink)? {
            Status::End => Ok(()),
            Status::NeedInput => Err(err(
                ErrorKind::Internal,
                "reader asked for input after end_input",
            )),
        }
    }

    /// Sends available events to a sink until more input is needed or
    /// the stream ends. A sink error leaves the reader just after the
    /// rejected event, as with a call to `next` followed by `event`.
    ///
    /// ```
    /// use exi::{Reader, ReaderConfig, Status, OwnedEvent, Coding, Options};
    /// # use exi::grammar::GrammarSet;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let pool = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&pool)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let mut r: Reader = Reader::new(ReaderConfig::new(&grammars).options(byte))?;
    /// let mut events = Vec::<OwnedEvent>::new();
    /// r.feed(b"\x80\x01\x02");
    /// assert_eq!(r.drain(&mut events)?, Status::NeedInput);
    /// r.feed(b"a\x00");
    /// r.end_input();
    /// assert_eq!(r.drain(&mut events)?, Status::End);
    /// assert_eq!(events.len(), 4);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn drain<K: EventSink + ?Sized>(
        &mut self,
        sink: &mut K,
    ) -> Result<Status> {
        loop {
            // The pull reader handles headers, boundaries, and
            // incomplete events.
            // Borrow in place: moving the event out of the step can
            // copy it twice.
            match self.next() {
                Ok(Step::Event(ref ev, _)) => sink.event(ev)?,
                Ok(Step::NeedInput) => return Ok(Status::NeedInput),
                Ok(Step::End) => return Ok(Status::End),
                Err(e) => return Err(e),
            }
            if self.cfg.sequence == Sequence::Frames
                || self.blocks()
                || self.spilling
            {
                continue;
            }
            let sess = self.sess.as_mut().unwrap();
            if sess.st.prefixes() || sess.st.opts.self_contained() {
                continue;
            }

            // Borrow both halves until the last complete event.
            // TryTables lets next() retry a split event or a name that
            // needs a probe.
            let (a, b) = self.ring.filled();
            let mut d =
                BodyDecoder::new(sess.st.opts.coding(), a, b, self.bit);
            let mut used = d.bit_position();
            while sess.st.top != Top::Done {
                self.dec.clear();
                let mut tables = TryTables::new(&mut sess.tables);
                if engine::decode(
                    &sess.st,
                    &mut d,
                    &mut tables,
                    &mut self.dec,
                    false,
                )
                .is_err()
                {
                    break;
                }
                if let Err(e) = sess.apply(&mut self.dec) {
                    let pos = Position {
                        byte: self.pos + used / 8,
                        bit: (used % 8) as u8,
                        ..self.position_now()
                    };
                    self.advance_input(d.bit_position(), false);
                    return Err(self.fail(e, pos));
                }
                if sess.st.top == Top::Done {
                    d.align();
                }
                used = d.bit_position();
                self.events += 1;
                self.depth_out = sess.st.depth();
                if let Err(e) = sink.event(&sess.event(&self.dec)) {
                    self.advance_input(used, false);
                    return Err(e);
                }
            }
            self.advance_input(used, false);
        }
    }
}
