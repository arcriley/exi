// src/writer/output.rs
//
// EXI header, frame buffering and access to the output sink
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use alloc::vec::Vec;

use super::{Writer, WriterConfig, state};
use crate::coding::body::BodyEncoder;
use crate::coding::{Encoder, Sink};
use crate::header::write_header;
use crate::{Coding, Position, Result, Sequence};

/// The sink as the encoder sees it: with `Sequence::Frames` output
/// collects in a frame buffer and reaches the sink at `end_frame`.
pub(super) struct FrameSink<S: Sink> {
    pub(super) sink: S,
    frames: bool,
    buf: Vec<u8>,
    last: Vec<u8>,
}

impl<S: Sink> Sink for FrameSink<S> {
    fn write(&mut self, octets: &[u8]) -> Result<()> {
        if self.frames {
            self.buf.extend_from_slice(octets);
            Ok(())
        } else {
            self.sink.write(octets)
        }
    }
}

impl<S: Sink> FrameSink<S> {
    pub(super) fn push_frame(&mut self) -> Result<()> {
        self.sink.write(&self.buf)?;
        self.last.clear();
        core::mem::swap(&mut self.last, &mut self.buf);
        Ok(())
    }
}

impl<'g, S: Sink> Writer<'g, S> {
    /// ED, padding, flush.
    ///
    /// ```
    /// use exi::{Coding, ErrorKind, EventSink, Header, Options, Writer, WriterConfig};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// # #[cfg(feature = "bit-packed")] {
    /// let bits = Options::builder().coding(Coding::BitPacked).build()?;
    /// let mut w = Writer::new(Vec::new(), WriterConfig::new(bits, &grammars).header(Header::Bare { cookie: false }))?;
    /// w.start_element("a")?;
    /// w.end_element()?;
    /// w.end_document()?;
    /// assert_eq!(w.position().bit, 0);                         // padded to an octet
    /// assert_eq!(w.end_document().unwrap_err().kind(), ErrorKind::State);  // once only
    /// # }
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn end_document(&mut self) -> Result<()> {
        self.guard(|w| w.end_doc())
    }
    /// Commits a buffered start tag and pushes complete octets; returns
    /// the bits still pending (always 0 for byte-aligned coding).
    ///
    /// ```
    /// use exi::{Coding, EventSink, Header, Options, Writer, WriterConfig};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let opts = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let cfg = WriterConfig::new(opts, &grammars).header(Header::Bare { cookie: false });
    /// let mut writer = Writer::new(Vec::new(), cfg)?;
    /// writer.start_element("a")?;
    /// assert_eq!(writer.flush()?, 0);
    /// assert_eq!(writer.position().byte, 3); // body octets
    /// writer.end_element()?;
    /// writer.end_document()?;
    /// assert_eq!(writer.into_sink(), [0x80, 0x01, 0x02, b'a', 0x00]);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn flush(&mut self) -> Result<u8> {
        self.guard(|w| {
            w.start()?;
            w.commit()?;
            w.enc.flush()
        })
    }
    /// `Sequence::Frames`: the octets of the frame that just ended.
    /// Valid until the next call on the writer.
    ///
    /// # Errors
    ///
    /// `ErrorKind::State` unless a top-level element has just ended.
    ///
    /// Frames: two messages on one connection, each handed over as soon
    /// as it ends.
    ///
    /// ```
    /// use exi::{Writer, WriterConfig, Options, Coding, Header, EventSink, Sequence};
    /// use exi::grammar::GrammarSet;
    /// use exi::strings::{GlobalStrings, GlobalConfig};
    /// let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let set = GrammarSet::schemaless();
    /// let grammars = set.attach(&strings)?;
    /// let frag = Options::builder().coding(Coding::ByteAligned).fragment(true).build()?;
    /// let cfg = WriterConfig::new(frag, &grammars).header(Header::Bare { cookie: false }).sequence(Sequence::Frames);
    /// let mut w = Writer::new(Vec::new(), cfg)?;
    /// w.start_element("m")?;
    /// w.end_element()?;
    /// // Header, FragmentContent SE(*) 0 of 2, the name, EE 0.0.
    /// assert_eq!(w.end_frame()?.to_vec(), [0x80, 0x00, 0x01, 0x02, b'm', 0x00]);
    /// w.start_element("m")?;
    /// w.end_element()?;
    /// // FragmentContent learned SE(m): SE(m) 0 of 3. m learned EE: 0 of 2.
    /// assert_eq!(w.end_frame()?.to_vec(), [0x00, 0x00]);
    /// assert_eq!(w.end_frame().unwrap_err().kind(), exi::ErrorKind::State);   // no element since
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn end_frame(&mut self) -> Result<&[u8]> {
        self.guard(|w| {
            if w.cfg.sequence != Sequence::Frames {
                return Err(state("end_frame without Sequence::Frames"));
            }
            if !w.frame_ready {
                return Err(state(
                    "end_frame is valid right after a top-level element ends",
                ));
            }
            w.frame_ready = false;
            w.enc.sink_mut().push_frame()
        })?;
        Ok(&self.enc.sink().last)
    }
    /// Where the next event starts: octets and bits of the body, and events written.
    ///
    /// ```
    /// use exi::{Coding, EventSink, Header, Options, Writer, WriterConfig};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// # #[cfg(feature = "bit-packed")] {
    /// let bits = Options::builder().coding(Coding::BitPacked).build()?;
    /// let mut w = Writer::new(Vec::new(), WriterConfig::new(bits, &grammars).header(Header::Bare { cookie: false }))?;
    /// assert_eq!(w.position().event, 0);
    /// w.start_element("a")?;
    /// w.flush()?;
    /// let p = w.position();
    /// assert_eq!(p.event, 1);                                  // events given; SD is implied
    /// assert!(p.bit != 0);                                     // mid-octet
    /// # }
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn position(&self) -> Position {
        let bits = self.enc.bit_position();
        Position {
            byte: bits / 8,
            bit: (bits % 8) as u8,
            event: self.events,
            line: 0,
            column: 0,
        }
    }

    /// The sink, for inspecting what has been written so far (for
    /// example [`SliceSink::written`](crate::coding::SliceSink::written)
    /// and [`SliceSink::remaining`](crate::coding::SliceSink::remaining))
    /// without consuming the writer.
    ///
    /// ```
    /// use exi::{Coding, EventSink, Header, Options, Writer, WriterConfig};
    /// use exi::coding::SliceSink;
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let mut buf = [0u8; 16];
    /// let cfg = WriterConfig::new(byte, &grammars).header(Header::Bare { cookie: false });
    /// let mut w = Writer::new(SliceSink::new(&mut buf), cfg)?;
    /// w.start_element("a")?;
    /// w.end_element()?;
    /// w.end_document()?;
    /// assert_eq!(w.sink().written(), [0x80, 0x01, 0x02, b'a', 0x00]);
    /// assert_eq!(w.sink().remaining(), 11);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn sink(&self) -> &S {
        &self.enc.sink().sink
    }
    /// The sink, with everything written to it.
    ///
    /// ```
    /// use exi::{Coding, EventSink, Header, Options, Writer, WriterConfig};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let mut w = Writer::new(vec![0xFF], WriterConfig::new(byte, &grammars).header(Header::Bare { cookie: false }))?;
    /// w.start_element("a")?;
    /// w.end_element()?;
    /// w.end_document()?;
    /// assert_eq!(w.into_sink(), [0xFF, 0x80, 0x01, 0x02, b'a', 0x00]);   // appended
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn into_sink(self) -> S {
        self.enc.into_sink().sink
    }

    /// The sink, for the C API's accumulating writer.
    #[cfg(feature = "capi")]
    pub(crate) fn sink_mut(&mut self) -> &mut S {
        &mut self.enc.sink_mut().sink
    }

    pub(super) fn encoder(
        sink: S,
        cfg: &WriterConfig<'g>,
    ) -> BodyEncoder<FrameSink<S>> {
        let frames = cfg.sequence == Sequence::Frames;
        BodyEncoder::new(
            &cfg.options,
            cfg.deflate_level,
            FrameSink { sink, frames, buf: Vec::new(), last: Vec::new() },
        )
    }

    pub(super) fn start(&mut self) -> Result<()> {
        if !self.started {
            if cfg!(feature = "bit-packed")
                && self.cfg.options.coding() == Coding::BitPacked
            {
                // The body continues in the header's last octet.
                crate::header::write_header_bits(
                    &mut self.enc,
                    self.cfg.header,
                    &self.cfg.options,
                )?;
            } else {
                write_header(
                    self.enc.sink_mut(),
                    self.cfg.header,
                    &self.cfg.options,
                )?;
            }
            self.started = true;
        }
        Ok(())
    }
}
