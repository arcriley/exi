// src/reader.rs
//
// Pull parser for EXI Streams
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! # Use
//!
//! Give input with [`Reader::feed`] (or [`Reader::buffer`] and
//! [`Reader::commit`]), call [`Reader::end_input`] after the last of
//! it, and call [`Reader::next`] until it returns `Step::NeedInput`
//! (give more) or `Step::End`. Each event is returned as soon as all
//! its octets have been given; the reader never waits for the end of
//! the document. With pre-compression and compression, events come a
//! block at a time: a block's values follow its structure, so its
//! events are returned once the whole block has arrived (EXI §9).
//!
//! # The header
//!
//! The reader reads the header first ([`crate::header`]). Options in
//! the header govern; the options given with [`ReaderConfig::options`]
//! are used only when the header has none. With neither,
//! `ErrorKind::Header`.
//!
//! | Options of the stream | Result |
//! |---|---|
//! | `Coding::ByteAligned` | read |
//! | `Coding::BitPacked` | read with the feature `bit-packed` (default); else `ErrorKind::Unsupported` |
//! | `Coding::PreCompression`, `Coding::Compression` | read with the feature `compression` (default); else `ErrorKind::Unsupported` |
//! | schema-informed, not `strict`, and `selfContained` | `ErrorKind::Unsupported` |
//! | `schemaId` given but the grammars are schema-less, or `schemaId` nil but the grammars are schema-informed | `ErrorKind::Schema` |
//!
//! A `schemaId` that names a schema is not resolved: the reader trusts
//! the grammars it was given. Giving the wrong schema-informed grammars
//! does not fail; it decodes wrong data.
//!
//! # What the reader reports
//!
//! - Names carry their [`NameId`](crate::NameId) (except names learned inside a
//!   self-contained element) and their [`GlobalName`](crate::GlobalName).
//! - Prefixes: with `Preserve.prefixes`, names carry their prefixes and
//!   NS events arrive. Without it, names have no prefix; writers of XML
//!   text generate them.
//! - `EndElement` carries the element's name.
//! - Values are typed by their schema type;
//!   [`EventMeta::flags`](crate::EventMeta) says when a value is
//!   lexical.
//! - Strings in events borrow the reader until the next call to `next`.
//!
//! # Stream sequences
//!
//! | [`Sequence`] | Input | After ED |
//! |---|---|---|
//! | `Single` | one stream | `End` once input has ended |
//! | `Streams` | complete streams back to back, each with its own header | the next stream's SD, `NeedInput`, or `End` once input has ended |
//! | `Frames` | one fragment stream given one frame at a time: each frame is fed, then [`Reader::end_frame`] | (see below) |
//!
//! With `Frames` the options must set `fragment` and byte alignment, or
//! [`Reader::new`] fails with `ErrorKind::Arg`. The first frame begins
//! with the header. After each `end_frame` the reader returns that
//! frame's events, then `NeedInput`. A frame must hold exactly one
//! complete top-level element: a frame that ends inside one, or holds
//! octets after it, is `ErrorKind::Grammar`. `end_input` after a
//! complete frame ends the stream normally without an ED (a libexi
//! convention: long connections close without one).
//!
//! # Limits and errors
//!
//! Every [`Limits`] field the reader checks is checked before
//! allocating. An event larger than the ring is held whole until it is
//! complete, up to 4 × `max_value_chars` octets (or `max_binary_bytes`)
//! plus 64 KiB; a larger one, such as a DOCTYPE with several long
//! parts, is `ErrorKind::Limit`. Input that ends inside an event after
//! `end_input` is `ErrorKind::Truncated`; events already returned
//! remain valid. After any error the reader is poisoned: every later
//! call to `next` returns `ErrorKind::State`.

use alloc::collections::VecDeque;
use alloc::string::String;

#[cfg(feature = "compression")]
use crate::coding::block::BlockRead;
use crate::engine::{Decoded, err};
use crate::error::Position;
use crate::event::{Event, EventMeta};
use crate::grammar::Grammars;
use crate::input::InputRing;
use crate::stream::{EventSink, EventSource, Status, Step};
use crate::{Coding, ErrorKind, Limits, Options, Result};

// Follow next() to step in delivery.rs, then advance in decode.rs.
// input.rs feeds the ring. bulk.rs sends events straight to a sink.
// Both read_event and the bulk loop in drain use Session::apply in
// session.rs to commit a complete event.
#[cfg(feature = "compression")]
mod blocks;
mod bulk;
mod config;
mod decode;
mod delivery;
mod input;
mod session;

use delivery::Out;
use input::Spill;
use session::Session;

/// How streams follow each other (module documentation).
///
/// ```
/// use exi::Sequence;
/// assert_eq!(Sequence::default(), Sequence::Single);
/// ```
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Sequence {
    #[default]
    Single,
    Streams,
    Frames,
}

impl Sequence {
    pub(crate) fn check_options(self, opts: &Options) -> Result<()> {
        if self == Self::Frames
            && !(opts.fragment() && opts.coding() == Coding::ByteAligned)
        {
            return Err(err(
                ErrorKind::Arg,
                "frames need fragment and byte alignment",
            ));
        }
        Ok(())
    }
}

/// Configuration for a [`Reader`].
///
/// One configuration reads every coding: the header says which.
/// Pre-compression and compression streams arrive a block at a time.
///
/// ```
/// # #[cfg(all(feature = "bit-packed", feature = "compression"))] {
/// use exi::{Coding, EventSink, Options, OwnedEvent, Reader, ReaderConfig, Step, Writer, WriterConfig};
/// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// # let set = GrammarSet::schemaless();
/// # let grammars = set.attach(&strings)?;
/// let read = |cfg: ReaderConfig<'_>, bytes: &[u8]| -> exi::Result<Vec<OwnedEvent>> {
///     let mut r: Reader = Reader::new(cfg)?;
///     r.feed(bytes);
///     r.end_input();
///     let mut out = Vec::new();
///     while let Step::Event(e, _) = r.next()? { out.push(e.to_owned()); }
///     Ok(out)
/// };
/// let mut seen = Vec::new();
/// for coding in [Coding::BitPacked, Coding::ByteAligned, Coding::PreCompression, Coding::Compression] {
///     let opts = Options::builder().coding(coding).build()?;
///     let mut w = Writer::new(Vec::new(), WriterConfig::new(opts, &grammars))?;
///     w.start_element("log")?;
///     for i in 0..200 {
///         w.start_element("entry")?;
///         w.attribute("n", i.to_string().as_str())?;
///         w.text("ok")?;
///         w.end_element()?;
///     }
///     w.end_element()?;
///     w.end_document()?;
///     let events = read(ReaderConfig::new(&grammars), &w.into_sink())?;
///     assert_eq!(events.len(), 2 + 2 + 200 * 4);
///     seen.push(events);
/// }
/// assert!(seen.windows(2).all(|p| p[0] == p[1]));      // every coding, the same events
/// # }
/// # Ok::<(), exi::Error>(())
/// ```
#[derive(Clone)]
pub struct ReaderConfig<'g> {
    grammars: &'g Grammars<'g>,
    options: Option<Options>,
    sequence: Sequence,
    limits: Limits,
}

/// A reader with an input ring of `N` octets (a power of two, at least
/// 64).
///
/// Setup used by the examples: global tables, schema-less grammars, and
/// options agreed out of band (byte-aligned), so each stream starts
/// with the bare header `0x80`.
///
/// ```
/// use exi::{Reader, ReaderConfig, Step, OwnedEvent, OwnedName, OwnedValue, Options, Coding};
/// use exi::grammar::GrammarSet;
/// use exi::strings::{GlobalStrings, GlobalConfig};
/// let strings = GlobalStrings::new(GlobalConfig::new())?;
/// let set = GrammarSet::schemaless();
/// let grammars = set.attach(&strings)?;
/// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
/// let mut r: Reader = Reader::new(ReaderConfig::new(&grammars).options(byte))?;
/// // <a>hi</a>: SE(*) with URI 1 ("" hit), local miss "a"; CH as 0.3; "hi" literal; EE 0.
/// r.feed(&[0x80, 0x01, 0x02, b'a', 0x03, 0x04, b'h', b'i', 0x00]);
/// r.end_input();
/// let mut events = Vec::new();
/// loop {
///     match r.next()? {
///         Step::Event(e, _) => events.push(e.to_owned()),
///         Step::NeedInput => unreachable!("all input was given"),
///         Step::End => break,
///     }
/// }
/// let a = OwnedName::new("", "a");
/// assert_eq!(events, [
///     OwnedEvent::StartDocument,
///     OwnedEvent::StartElement(a.clone()),
///     OwnedEvent::Characters(OwnedValue::Str("hi".into())),
///     OwnedEvent::EndElement(a),
///     OwnedEvent::EndDocument,
/// ]);
/// assert!(matches!(r.next()?, Step::End));          // End again: nothing more
/// # Ok::<(), exi::Error>(())
/// ```
///
/// Learned grammars: `<r><a/><a/></r>`. The second `a` is a hit in the
/// local-name table and uses the production `r` learned for it; `a`
/// learned its EE.
///
/// ```
/// # use exi::{Reader, ReaderConfig, Step, Options, Coding, Event};
/// # use exi::grammar::GrammarSet;
/// # use exi::strings::{GlobalStrings, GlobalConfig};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// # let set = GrammarSet::schemaless();
/// # let grammars = set.attach(&strings)?;
/// # let byte = Options::builder().coding(Coding::ByteAligned).build()?;
/// let mut r: Reader = Reader::new(ReaderConfig::new(&grammars).options(byte))?;
/// r.feed(&[0x80, 0x01, 0x02, b'r', 0x02, 0x01, 0x02, b'a', 0x00,
///          0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01]);
/// r.end_input();
/// let mut names = Vec::new();
/// while let Step::Event(e, meta) = r.next()? {
///     if let Event::StartElement(n) = e { names.push((n.local_name().to_owned(), n.id(), meta.depth)); }
/// }
/// assert_eq!(names, [
///     ("r".into(), Some(exi::NameId { uri: 0, local: 0 }), 1),
///     ("a".into(), Some(exi::NameId { uri: 0, local: 1 }), 2),
///     ("a".into(), Some(exi::NameId { uri: 0, local: 1 }), 2),
/// ]);
/// # Ok::<(), exi::Error>(())
/// ```
///
/// Input in pieces: every split point gives the same events, with
/// `NeedInput` between.
///
/// ```
/// # use exi::{Reader, ReaderConfig, Step, Options, Coding};
/// # use exi::grammar::GrammarSet;
/// # use exi::strings::{GlobalStrings, GlobalConfig};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// # let set = GrammarSet::schemaless();
/// # let grammars = set.attach(&strings)?;
/// # let byte = Options::builder().coding(Coding::ByteAligned).build()?;
/// let stream = [0x80, 0x01, 0x02, b'a', 0x03, 0x04, b'h', b'i', 0x00];
/// let read = |chunks: &[&[u8]]| -> exi::Result<Vec<exi::OwnedEvent>> {
///     let mut r: Reader = Reader::new(ReaderConfig::new(&grammars).options(byte.clone()))?;
///     let mut out = Vec::new();
///     for (i, c) in chunks.iter().enumerate() {
///         assert_eq!(r.feed(c), c.len());
///         if i + 1 == chunks.len() { r.end_input(); }
///         loop {
///             match r.next()? {
///                 Step::Event(e, _) => out.push(e.to_owned()),
///                 Step::NeedInput | Step::End => break,
///             }
///         }
///     }
///     Ok(out)
/// };
/// let whole = read(&[&stream])?;
/// for cut in 1..stream.len() {
///     assert_eq!(read(&[&stream[..cut], &stream[cut..]])?, whole, "cut at {cut}");
/// }
/// let bytes: Vec<&[u8]> = stream.iter().map(core::slice::from_ref).collect();
/// assert_eq!(read(&bytes)?, whole);                       // one octet at a time
/// # Ok::<(), exi::Error>(())
/// ```
///
/// Errors: truncated input, an out-of-range value, poisoning, missing
/// options, and a limit.
///
/// ```
/// # use exi::{Reader, ReaderConfig, Step, Options, Coding, ErrorKind, Limits};
/// # use exi::grammar::GrammarSet;
/// # use exi::strings::{GlobalStrings, GlobalConfig};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// # let set = GrammarSet::schemaless();
/// # let grammars = set.attach(&strings)?;
/// # let byte = Options::builder().coding(Coding::ByteAligned).build()?;
/// let run = |cfg: ReaderConfig<'_>, input: &[u8]| -> exi::Result<()> {
///     let mut r: Reader = Reader::new(cfg)?;
///     r.feed(input);
///     r.end_input();
///     loop { if let Step::End = r.next()? { return Ok(()); } }
/// };
/// let cfg = || ReaderConfig::new(&grammars).options(byte.clone());
/// assert_eq!(run(cfg(), &[0x80, 0x01, 0x02, b'a']).unwrap_err().kind(), ErrorKind::Truncated);
/// assert_eq!(run(cfg(), &[0x80, 0x04]).unwrap_err().kind(), ErrorKind::Grammar);  // URI 4 of 2 bits
/// assert_eq!(run(ReaderConfig::new(&grammars), &[0x80]).unwrap_err().kind(), ErrorKind::Header);
/// let shallow = cfg().limits(Limits::new().max_depth(1));
/// // <r><a/></r> needs depth 2.
/// let nested = [0x80, 0x01, 0x02, b'r', 0x02, 0x01, 0x02, b'a', 0x00, 0x00];
/// assert_eq!(run(shallow, &nested).unwrap_err().kind(), ErrorKind::Limit);
///
/// let mut r: Reader = Reader::new(cfg())?;
/// r.feed(&[0x80, 0x04]);
/// r.end_input();
/// let _ = r.next();                                        // SD
/// assert_eq!(r.next().unwrap_err().kind(), ErrorKind::Grammar);
/// assert_eq!(r.next().unwrap_err().kind(), ErrorKind::State);   // poisoned
/// # Ok::<(), exi::Error>(())
/// ```
///
/// Options in the header govern; the stream below says byte-aligned in
/// its own header.
///
/// ```
/// # use exi::{Reader, ReaderConfig, Step, Coding};
/// # use exi::grammar::GrammarSet;
/// # use exi::strings::{GlobalStrings, GlobalConfig};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// # let set = GrammarSet::schemaless();
/// # let grammars = set.attach(&strings)?;
/// let mut r: Reader = Reader::new(ReaderConfig::new(&grammars))?;
/// r.feed(&[0xA0, 0x00, 0x4A, 0x01, 0x02, b'a', 0x00]);
/// r.end_input();
/// assert!(r.options().is_none());                          // the header is not read yet
/// assert!(matches!(r.next()?, Step::Event(exi::Event::StartDocument, _)));
/// assert_eq!(r.options().unwrap().coding(), Coding::ByteAligned);
/// # Ok::<(), exi::Error>(())
/// ```
///
/// A ring size that is not a power of two does not compile:
///
/// ```compile_fail
/// # use exi::grammar::GrammarSet;
/// # use exi::strings::{GlobalStrings, GlobalConfig};
/// # let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
/// # let set = GrammarSet::schemaless();
/// # let grammars = set.attach(&strings).unwrap();
/// let r: exi::Reader<'_, 100> = exi::Reader::new(exi::ReaderConfig::new(&grammars)).unwrap();
/// ```
pub struct Reader<'g, const N: usize = 4096> {
    ring: InputRing<N>,
    cfg: ReaderConfig<'g>,
    /// Input that did not fit the ring while one event was incomplete:
    /// decoding reads from here until it is used up, and new input is
    /// added here meanwhile.
    spill: Spill,
    spilling: bool,
    ended: bool,
    poisoned: bool,
    phase: Phase,
    sess: Option<Session<'g>>,
    dec: Decoded,
    out: Out,
    /// Octets consumed and fed since the reader started (frame ends use
    /// the same count).
    pos: u64,
    /// Bits already read of the first unconsumed octet: 0 unless the
    /// body is bit-packed.
    bit: u8,
    fed: u64,
    frame_ends: VecDeque<u64>,
    events: u64,
    depth_out: u32,
    skip_to: Option<u32>,
    /// Decoded events not yet returned.
    queue: VecDeque<(Out, EventMeta)>,
    /// Literal strings referenced by queued `OutVal::Lit` events,
    /// cleared whenever `queue` empties.
    str_buf: String,
    /// Pre-compression and compression: the block being read, and how
    /// many events at the front of the queue belong to blocks whose
    /// values are all read.
    #[cfg(feature = "compression")]
    block: Option<BlockRead>,
    #[cfg(feature = "compression")]
    released: usize,
    /// An SE is waiting for its NS events; it is at `collect_at` in the
    /// queue.
    collecting: bool,
    collect_at: usize,
    /// SC started while `collecting` still held the enclosing SE (and
    /// any NS events) in `queue`; resolve those from the saved outer
    /// partition until `Out::SC` is popped.
    sc_collect: bool,
    /// Self-contained elements: the next SE repeats the element (not
    /// returned); the next ED ends its fragment (not returned); the
    /// event just decoded is not returned.
    sc_se: bool,
    sc_ed: bool,
    suppress: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Phase {
    Header,
    Body,
    /// After ED of the last stream.
    End,
}

impl<'g, const N: usize> Reader<'g, N> {
    /// # Errors
    ///
    /// `ErrorKind::Arg` when the configuration is inconsistent:
    /// `Frames` with out-of-band options that do not set `fragment` and
    /// byte alignment.
    ///
    /// ```
    /// use exi::{Coding, ErrorKind, Options, Reader, ReaderConfig, Sequence};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let small = Reader::<64>::new(ReaderConfig::new(&grammars))?;   // a 64-octet ring
    /// let usual: Reader = Reader::new(ReaderConfig::new(&grammars))?; // 4096 octets
    /// assert_eq!((small.depth(), usual.depth()), (0, 0));
    ///
    /// let frag = Options::builder().coding(Coding::ByteAligned).fragment(true).build()?;
    /// let frames = ReaderConfig::new(&grammars).sequence(Sequence::Frames);
    /// assert!(Reader::<64>::new(frames.clone().options(frag)).is_ok());
    /// let bits = Options::builder().fragment(true).build()?;              // bit-packed
    /// assert_eq!(Reader::<64>::new(frames.options(bits)).err().unwrap().kind(), ErrorKind::Arg);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn new(cfg: ReaderConfig<'g>) -> Result<Self> {
        let () = InputRing::<N>::VALID;
        if let Some(opts) = &cfg.options {
            cfg.sequence.check_options(opts)?;
        }
        Ok(Reader {
            ring: InputRing::new(),
            cfg,
            spill: Spill::default(),
            spilling: false,
            ended: false,
            poisoned: false,
            phase: Phase::Header,
            sess: None,
            dec: Decoded::default(),
            out: Out::None,
            pos: 0,
            bit: 0,
            fed: 0,
            frame_ends: VecDeque::new(),
            events: 0,
            depth_out: 0,
            skip_to: None,
            queue: VecDeque::new(),
            str_buf: String::new(),
            #[cfg(feature = "compression")]
            block: None,
            #[cfg(feature = "compression")]
            released: 0,
            collecting: false,
            collect_at: 0,
            sc_collect: false,
            sc_se: false,
            sc_ed: false,
            suppress: false,
        })
    }

    /// The next event, `NeedInput`, or `End`.
    ///
    /// # Errors
    ///
    /// As the module documentation describes. After an error,
    /// `ErrorKind::State`.
    ///
    /// ```
    /// use exi::{Coding, ErrorKind, Event, Options, Reader, ReaderConfig, Step};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let mut r: Reader = Reader::new(ReaderConfig::new(&grammars).options(byte))?;
    /// r.feed(&[0x80, 0x01, 0x02]);                             // <a> cut inside its name
    /// assert!(matches!(r.next()?, Step::Event(Event::StartDocument, _)));
    /// assert!(matches!(r.next()?, Step::NeedInput));           // more may come
    /// r.end_input();
    /// assert_eq!(r.next().unwrap_err().kind(), ErrorKind::Truncated);  // it will not
    /// assert_eq!(r.next().unwrap_err().kind(), ErrorKind::State);
    /// # Ok::<(), exi::Error>(())
    /// ```
    #[allow(clippy::should_implement_trait)] // events borrow the reader: not an Iterator
    pub fn next(&mut self) -> Result<Step<'_>> {
        self.skip_to = None;
        self.step()
    }

    /// The stream's options, once the header has been read.
    ///
    /// ```
    /// use exi::{Coding, Options, Reader, ReaderConfig};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let mut r: Reader = Reader::new(ReaderConfig::new(&grammars))?;
    /// // Options in the header: byte-aligned.
    /// r.feed(&[0xA0, 0x00, 0x4A, 0x01, 0x02, b'a', 0x00]);
    /// r.end_input();
    /// assert_eq!(r.options(), None);
    /// r.next()?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// assert_eq!(r.options(), Some(&byte));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn options(&self) -> Option<&Options> {
        self.sess.as_ref().map(|s| &s.st.opts)
    }
    /// Where the next event starts.
    ///
    /// ```
    /// use exi::{Coding, Options, Reader, ReaderConfig};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let mut r: Reader = Reader::new(ReaderConfig::new(&grammars).options(byte))?;
    /// r.feed(&[0x80, 0x01, 0x02, b'a', 0x00]);
    /// r.end_input();
    /// assert_eq!((r.position().byte, r.position().event), (0, 0));
    /// r.next()?;                                               // SD, after the header
    /// assert_eq!((r.position().byte, r.position().event), (1, 1));
    /// r.next()?;                                               // SE(a), 3 octets
    /// assert_eq!((r.position().byte, r.position().event), (4, 2));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn position(&self) -> Position {
        self.position_now()
    }
    /// Open elements.
    ///
    /// ```
    /// use exi::{Coding, Options, Reader, ReaderConfig, Step};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let mut r: Reader = Reader::new(ReaderConfig::new(&grammars).options(byte))?;
    /// // <r><a/></r>
    /// r.feed(&[0x80, 0x01, 0x02, b'r', 0x02, 0x01, 0x02, b'a', 0x00, 0x00]);
    /// r.end_input();
    /// let mut depths = Vec::new();
    /// while let Step::Event(..) = r.next()? { depths.push(r.depth()); }
    /// assert_eq!(depths, [0, 1, 2, 1, 0, 0]);                 // SD SE SE EE EE ED
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn depth(&self) -> u32 {
        self.depth_out
    }
    /// Decodes the rest of the current element without returning its
    /// events. Values are still decoded, to keep the string tables in
    /// step, so this saves conversion, not decoding.
    ///
    /// Returns `Status::End` once the element's EE has been read (or
    /// the stream ended), and `Status::NeedInput` when input runs out
    /// first: give more and call it again. Calling `next` instead gives
    /// up the skip.
    ///
    /// ```
    /// use exi::{Coding, Event, Options, Reader, ReaderConfig, Status, Step};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let options = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let mut reader = Reader::<64>::new(ReaderConfig::new(&grammars).options(options))?;
    /// reader.feed(&[0x80, 0x01, 0x02, b'a']);
    /// assert!(matches!(reader.next()?, Step::Event(Event::StartDocument, _)));
    /// assert!(matches!(reader.next()?, Step::Event(Event::StartElement(_), _)));
    /// assert_eq!(reader.skip_element()?, Status::NeedInput);
    /// reader.feed(&[0x00]);
    /// reader.end_input();
    /// assert_eq!(reader.skip_element()?, Status::End);
    /// assert!(matches!(reader.next()?, Step::Event(Event::EndDocument, _)));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn skip_element(&mut self) -> Result<Status> {
        // Returns `End` once the element is skipped (or the stream
        // ended), `NeedInput` to be called again after more input.
        let target = match self.skip_to {
            Some(t) => t,
            None => {
                let d = self.depth();
                if d == 0 {
                    return Err(err(
                        ErrorKind::State,
                        "skip_element outside an element",
                    ));
                }
                self.skip_to = Some(d - 1);
                d - 1
            }
        };
        loop {
            match self.step()? {
                Step::Event(Event::EndElement(_), _) => {
                    if self.depth() <= target {
                        self.skip_to = None;
                        return Ok(Status::End);
                    }
                }
                Step::Event(..) => {}
                Step::NeedInput => return Ok(Status::NeedInput),
                Step::End => {
                    self.skip_to = None;
                    return Ok(Status::End);
                }
            }
        }
    }
    /// Starts a new stream with the same configuration, keeping
    /// allocations: for servers that read many short streams. Clears a
    /// poisoned state.
    ///
    /// ```
    /// use exi::{Coding, ErrorKind, Options, Reader, ReaderConfig, Step};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let mut r: Reader = Reader::new(ReaderConfig::new(&grammars).options(byte))?;
    /// r.feed(&[0x80, 0x04]);                                   // a URI that does not exist
    /// r.end_input();
    /// r.next()?;
    /// assert_eq!(r.next().unwrap_err().kind(), ErrorKind::Grammar);
    /// assert_eq!(r.next().unwrap_err().kind(), ErrorKind::State);
    /// r.reset();
    /// r.feed(&[0x80, 0x01, 0x02, b'a', 0x00]);
    /// r.end_input();
    /// let mut n = 0;
    /// while let Step::Event(..) = r.next()? { n += 1; }
    /// assert_eq!(n, 4);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn reset(&mut self) {
        self.ring.clear();
        self.spill.clear();
        self.spilling = false;
        self.ended = false;
        self.poisoned = false;
        self.phase = Phase::Header;
        self.sess = None;
        self.dec.clear();
        self.out = Out::None;
        self.pos = 0;
        self.bit = 0;
        self.fed = 0;
        self.frame_ends.clear();
        self.events = 0;
        self.depth_out = 0;
        self.skip_to = None;
        self.queue.clear();
        self.str_buf.clear();
        #[cfg(feature = "compression")]
        {
            self.block = None;
            self.released = 0;
        }
        self.collecting = false;
        self.sc_collect = false;
        self.collect_at = 0;
        self.sc_se = false;
        self.sc_ed = false;
        self.suppress = false;
    }
    /// Starts a new stream with `grammars`, keeping the rest of the
    /// configuration and allocations. Clears a poisoned state.
    ///
    /// ```
    /// use exi::{Coding, EventSink, Header, Options, OwnedEvent, OwnedName, Reader, ReaderConfig, Writer, WriterConfig};
    /// use exi::grammar::{GrammarSet, informed::Prod};
    /// # use exi::{strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let schemaless = GrammarSet::schemaless();
    /// let mut b = GrammarSet::builder();
    /// let empty = b.complex_type(None, vec![vec![Prod::EE]]);
    /// let ping = b.element(OwnedName::new("", "ping"), empty, false);
    /// b.global(ping);
    /// let informed = b.build()?;
    /// let (g_less, g_inf) = (schemaless.attach(&strings)?, informed.attach(&strings)?);
    ///
    /// let strict = Options::builder().coding(Coding::ByteAligned).strict(true).build()?;
    /// let mut w = Writer::new(Vec::new(), WriterConfig::new(strict, &g_inf).header(Header::WithOptions { cookie: false }))?;
    /// w.start_element("ping")?;
    /// w.end_element()?;
    /// w.end_document()?;
    /// let strict_bytes = w.into_sink();
    ///
    /// let mut r = Reader::<64>::new(ReaderConfig::new(&g_less))?;
    /// let mut events: Vec<OwnedEvent> = Vec::new();
    /// r.decode_all(&[0xA0, 0x00, 0x4A, 0x01, 0x02, b'a', 0x00], &mut events)?;
    /// assert_eq!(events.len(), 4);
    ///
    /// r.reset_with_grammars(&g_inf);
    /// events.clear();
    /// r.decode_all(&strict_bytes, &mut events)?;
    /// assert!(matches!(&events[1], OwnedEvent::StartElement(n) if n.as_name().local_name() == "ping"));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn reset_with_grammars(&mut self, grammars: &'g Grammars<'g>) {
        self.cfg.grammars = grammars;
        self.reset();
    }
}

impl<const N: usize> EventSource for Reader<'_, N> {
    fn next(&mut self) -> Result<Step<'_>> {
        Reader::next(self)
    }
    fn drain(&mut self, sink: &mut dyn EventSink) -> Result<Status> {
        Reader::drain(self, sink)
    }
}

#[cfg(not(feature = "compression"))]
impl<'g, const N: usize> Reader<'g, N> {
    fn blocks(&self) -> bool {
        false
    }
    fn inflated(&self) -> bool {
        false
    }
    fn in_values(&self) -> bool {
        false
    }
    fn can_release(&self) -> bool {
        true
    }
    fn popped(&mut self) {}
    fn note_deferred(&mut self) {}
    fn after_enqueue(&mut self, _is_ed: bool) -> Result<()> {
        Ok(())
    }
    fn inflate_stream(&mut self) -> Result<bool> {
        Ok(true)
    }
    fn read_values(&mut self) -> Result<bool> {
        Ok(true)
    }
}
