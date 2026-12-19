// src/writer.rs
//
// The EXI writer events in/out and coding options
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! # Use
//!
//! Create a [`Writer`] over a [`Sink`], send events through
//! [`EventSink`] (or its provided methods), and finish with
//! [`Writer::end_document`]. SD is implicit before the first
//! event; an explicit `StartDocument` event is accepted once, first.
//!
//! # Rules the writer applies
//!
//! 1. **Header.** Written before the first event:
//!    [`WriterConfig::header`], default `Header::WithOptions { cookie:
//!    false }`.
//! 2. **Start tags are buffered** until the first content event,
//!    `end_element` or `flush`, then written in EXI's order: SE, NS
//!    events, `xsi:type`, `xsi:nil`, then the other attributes. Under
//!    schema-informed grammars the declared attributes are sorted by
//!    local name, then URI; callers need not sort. Schema-less streams
//!    keep the order of the remaining attributes.
//! 3. **Events the options do not keep are dropped** without error:
//!    comments without `Preserve.comments`, and so on (see
//!    [`crate::event`]).
//! 4. **`xmlns` attributes** given as attributes become NS events with
//!    `Preserve.prefixes`, and are dropped without it. Namespace
//!    declarations are never written as attributes.
//! 5. **Names** use the session's string tables and learned productions are always
//!    used when they exist.
//! 6. **Typed values** (schema-informed): a value given as text for a
//!    typed slot is parsed into the slot's datatype; a typed value is
//!    checked against it.
//! 7. **Refused events**: under `strict`, an event that fits no
//!    production — an undeclared element or attribute, a value the type
//!    cannot hold, a missing required attribute before content —
//!    returns `ErrorKind::Unencodable`. Nothing is written and nothing
//!    changes; the writer stays usable. The caller skips the event (for
//!    a start element, the whole element) and carries on. A buffered
//!    start tag (rule 2) is written before the next event is matched,
//!    because what may follow depends on the whole tag. When the
//!    element's type has sub-types, its attributes are checked only
//!    then (an `xsi:type` could still come), and a refusal there
//!    poisons the writer: the SE is already written.
//! 8. **Insignificant whitespace** (schema-informed): character data
//!    that is all XML whitespace, where the state has no CH production,
//!    is dropped. Indentation between elements of element-only content
//!    is not part of the document's data (EXIficient does the same).
//! 9. **Empty values** (schema-informed): an element that ends where
//!    its state allows only CH, such as `<name/>` of type `xs:string`,
//!    gets an empty value first. An empty value the type cannot hold,
//!    such as `<count/>` of type `xs:int`, is `Unencodable`.
//! 10. **Blocks** (pre-compression and compression): values wait until
//!     their block of `blockSize` values is complete, then go out in
//!     channel order, with the string tables updated in that order (EXI
//!     §9, `crate::coding::block`). The DEFLATE level is
//!     [`WriterConfig::deflate_level`].
//! 11. **Ends.** `end_document` writes ED, pads to an octet, writes the
//!     last block, and flushes. It is an error (`ErrorKind::State`)
//!     while elements are open, or before the document element of a
//!     non-fragment stream.
//!
//! Every other error poisons the writer: later calls return
//! `ErrorKind::State`.
//!
//! # Flushing
//!
//! [`Writer::flush`] commits a buffered start tag and pushes every
//! complete octet to the sink. What stays behind depends on the coding:
//!
//! | Coding | Held after `flush` |
//! |---|---|
//! | byte-aligned | nothing: the receiver has every event written so far |
//! | bit-packed | up to 7 bits of the last event (`flush` returns how many) |
//! | pre-compression, compression | the whole current block, until it fills or the document ends |
//!
//! # Frames
//!
//! With `Sequence::Frames` the options must set `fragment` and byte
//! alignment, or [`Writer::new`] fails with `ErrorKind::Arg`. The
//! header goes at the start of the first frame. [`Writer::end_frame`]
//! is valid right after a top-level element ends, and returns
//! the octets written since the previous frame. Joined end to end, the
//! frames are one EXI fragment stream; `end_document` adds its ED.

use alloc::string::String;
use alloc::vec::Vec;

use crate::coding::body::BodyEncoder;
use crate::coding::Sink;
use crate::engine::{self, State, WriteCode, check_options, err};
use crate::event::Event;
use crate::grammar::informed::ElementId;
use crate::grammar::{Grammars, Terminal};
use crate::header::Header;
use crate::name::OwnedName;
use crate::reader::Sequence;
use crate::stream::EventSink;
use crate::tables::{NameCache, SessionTables};
use crate::value::OwnedValue;
use crate::{Coding, ErrorKind, Limits, Options, Result};

// EventSink::event enters handle in canonical.rs. After any text
// buffering, handle_event in body.rs dispatches the event. It shares
// the wire.rs coding methods with the start tag writer in attributes.rs.
mod attributes;
mod body;
mod canonical;
mod config;
mod deviations;
mod output;
mod tag;
mod wire;

use canonical::{CText, CanonicalElement};
use output::FrameSink;

/// Configuration for a [`Writer`].
///
/// Every coding writes the same events: attributes, prefixed names, namespaces and
/// repeated values here are read back unchanged.
///
/// ```
/// # #[cfg(all(feature = "bit-packed", feature = "compression"))] {
/// use exi::{Coding, EventSink, Options, OwnedEvent, Preserve, Reader, ReaderConfig, Step, Writer, WriterConfig};
/// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// # let set = GrammarSet::schemaless();
/// # let grammars = set.attach(&strings)?;
/// let mut seen: Vec<Vec<OwnedEvent>> = Vec::new();
/// for coding in [Coding::BitPacked, Coding::ByteAligned, Coding::PreCompression, Coding::Compression] {
///     let opts = Options::builder()
///         .coding(coding)
///         .preserve(Preserve::PREFIXES)
///         .build()?;
///     let mut w = Writer::new(Vec::new(), WriterConfig::new(opts, &grammars))?;
///     w.start_element(("urn:feed", "feed"))?;
///     w.namespace("", "urn:feed")?;
///     w.namespace("x", "urn:x")?;
///     for i in 0..150 {
///         w.start_element(("urn:feed", "item"))?;
///         w.attribute("id", i.to_string().as_str())?;
///         w.attribute(("urn:x", "kind"), if i % 2 == 0 { "even" } else { "odd" })?;
///         w.text("same text")?;
///         w.end_element()?;
///     }
///     w.end_element()?;
///     w.end_document()?;
///     let bytes = w.into_sink();
///     let mut r: Reader = Reader::new(ReaderConfig::new(&grammars))?;
///     r.feed(&bytes);
///     r.end_input();
///     let mut events = Vec::new();
///     while let Step::Event(e, _) = r.next()? { events.push(e.to_owned()); }
///     seen.push(events);
/// }
/// assert_eq!(seen[0].len(), 2 + 4 + 150 * 5);              // SD SE NS NS EE ED; SE AT AT CH EE
/// assert!(seen.windows(2).all(|p| p[0] == p[1]));
/// # }
/// # Ok::<(), exi::Error>(())
/// ```
#[derive(Clone)]
pub struct WriterConfig<'g> {
    options: Options,
    grammars: &'g Grammars<'g>,
    header: Header,
    sequence: Sequence,
    limits: Limits,
    count_deviations: bool,
    deflate_level: u32,
    canonical: bool,
    utc_time: bool,
}

/// What a schema did not declare by name, by kind: names matched by a
/// wildcard or by EXI's added productions (§8.5.4.4.1), and content
/// only those could encode.
///
/// ```
/// use exi::{Coding, DeviationKind, EventSink, OwnedName, Options, Writer, WriterConfig};
/// use exi::grammar::{GrammarSet, informed::Prod};
/// # use exi::strings::{GlobalConfig, GlobalStrings};
/// let mut b = GrammarSet::builder();
/// let empty = b.complex_type(None, vec![vec![Prod::EE]]);
/// let root = b.element(OwnedName::new("", "root"), empty, false);
/// b.global(root);
/// let set = b.build()?;
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// let grammars = set.attach(&strings)?;
/// let loose = Options::builder().coding(Coding::ByteAligned).build()?;
/// let mut w = Writer::new(Vec::new(), WriterConfig::new(loose, &grammars).count_deviations(true))?;
/// w.start_element("root")?;                                // declared empty
/// w.start_element("extra")?;
/// w.end_element()?;
/// w.text("note")?;
/// w.end_element()?;
/// w.end_document()?;
/// let kinds: Vec<DeviationKind> = w.deviations().unwrap().iter().map(|d| d.0).collect();
/// assert!(kinds.contains(&DeviationKind::Element));
/// assert!(kinds.contains(&DeviationKind::Text));
/// # Ok::<(), exi::Error>(())
/// ```
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeviationKind {
    /// An element the parent's type does not name: SE(\*) or
    /// SE(uri:\*).
    Element,
    /// An attribute the element's type does not name: AT(\*) or
    /// AT(uri:\*).
    Attribute,
    /// A declared attribute whose value its type cannot hold (AT
    /// \[untyped value\]).
    UntypedValue,
    /// Text where the type declares none, or that its type cannot hold
    /// (CH \[untyped\]).
    Text,
    /// An element that ended before its content model allowed (EE).
    EarlyEnd,
}

/// Counts of [`DeviationKind`]s, by element and name: what a page
/// needed that the schema lacks, for proposing the next schema
/// version.
///
/// ```
/// use exi::{DeviationKind, Deviations};
/// let mut d = Deviations::default();
/// d.add(DeviationKind::Attribute, "{urn:x}p", "{}data-x");
/// d.add(DeviationKind::Attribute, "{urn:x}p", "{}data-x");
/// assert_eq!(d.iter().next(), Some((DeviationKind::Attribute, "{urn:x}p", "{}data-x", 2)));
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Deviations {
    counts: alloc::collections::BTreeMap<(DeviationKind, String, String), u64>,
}

/// Writes one EXI stream (or a sequence of frames) to a sink.
///
/// Setup used by the examples: schema-less grammars, byte-aligned
/// options agreed out of band, so the header is the single octet
/// `0x80`.
///
/// ```
/// use exi::{Writer, WriterConfig, Options, Coding, Header, EventSink};
/// use exi::grammar::GrammarSet;
/// use exi::strings::{GlobalStrings, GlobalConfig};
/// let strings = GlobalStrings::new(GlobalConfig::new())?;
/// let set = GrammarSet::schemaless();
/// let grammars = set.attach(&strings)?;
/// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
/// let cfg = || WriterConfig::new(byte.clone(), &grammars).header(Header::Bare { cookie: false });
///
/// let mut w = Writer::new(Vec::new(), cfg())?;
/// w.start_element("a")?;
/// w.end_element()?;
/// w.end_document()?;
/// assert_eq!(w.into_sink(), [0x80, 0x01, 0x02, b'a', 0x00]);
///
/// // <a>hi</a>
/// let mut w = Writer::new(Vec::new(), cfg())?;
/// w.start_element("a")?;
/// w.text("hi")?;
/// w.end_element()?;
/// w.end_document()?;
/// assert_eq!(w.into_sink(), [0x80, 0x01, 0x02, b'a', 0x03, 0x04, b'h', b'i', 0x00]);
///
/// // <r><a>x</a><a>x</a></r>: the second "x" is a local hit; the second <a> uses the
/// // productions r and a learned the first time.
/// let mut w = Writer::new(Vec::new(), cfg())?;
/// w.start_element("r")?;
/// for _ in 0..2 { w.start_element("a")?; w.text("x")?; w.end_element()?; }
/// w.end_element()?;
/// w.end_document()?;
/// assert_eq!(w.into_sink(), [0x80, 0x01, 0x02, b'r', 0x02, 0x01, 0x02, b'a', 0x03, 0x03, b'x', 0x00,
///                            0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01]);
/// # Ok::<(), exi::Error>(())
/// ```
///
/// Order and state errors poison the writer.
///
/// ```
/// # use exi::{Writer, WriterConfig, Options, Coding, Header, EventSink, ErrorKind, Limits};
/// # use exi::grammar::GrammarSet;
/// # use exi::strings::{GlobalStrings, GlobalConfig};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// # let set = GrammarSet::schemaless();
/// # let grammars = set.attach(&strings)?;
/// # let byte = Options::builder().coding(Coding::ByteAligned).build()?;
/// # let cfg = || WriterConfig::new(byte.clone(), &grammars).header(Header::Bare { cookie: false });
/// let mut w = Writer::new(Vec::new(), cfg())?;
/// assert_eq!(w.end_element().unwrap_err().kind(), ErrorKind::State);   // nothing open
/// assert_eq!(w.start_element("a").unwrap_err().kind(), ErrorKind::State); // poisoned
///
/// let mut w = Writer::new(Vec::new(), cfg())?;
/// w.start_element("a")?;
/// assert_eq!(w.end_document().unwrap_err().kind(), ErrorKind::State);  // <a> still open
///
/// let mut w = Writer::new(Vec::new(), cfg())?;
/// w.start_element("a")?;
/// w.end_element()?;
/// assert_eq!(w.start_element("b").unwrap_err().kind(), ErrorKind::State); // a second root
///
/// let mut w = Writer::new(Vec::new(), cfg())?;
/// w.start_element("a")?;
/// w.text("x")?;
/// assert_eq!(w.attribute("late", "1").unwrap_err().kind(), ErrorKind::State); // after content
///
/// let mut w = Writer::new(Vec::new(), cfg().limits(Limits::new().max_depth(1)))?;
/// w.start_element("a")?;
/// assert_eq!(w.start_element("b").unwrap_err().kind(), ErrorKind::Limit);
///
/// let mut buf = [0u8; 2];
/// let mut w = Writer::new(exi::coding::SliceSink::new(&mut buf), cfg())?;
/// w.start_element("long-name")?;
/// assert_eq!(w.flush().unwrap_err().kind(), ErrorKind::BufferFull);
/// # Ok::<(), exi::Error>(())
/// ```
///
/// Events the options do not keep are dropped.
///
/// ```
/// # use exi::{Writer, WriterConfig, Options, Coding, Header, EventSink};
/// # use exi::grammar::GrammarSet;
/// # use exi::strings::{GlobalStrings, GlobalConfig};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// # let set = GrammarSet::schemaless();
/// # let grammars = set.attach(&strings)?;
/// # let byte = Options::builder().coding(Coding::ByteAligned).build()?;
/// # let cfg = || WriterConfig::new(byte.clone(), &grammars).header(Header::Bare { cookie: false });
/// let mut w = Writer::new(Vec::new(), cfg())?;
/// w.start_element("a")?;
/// w.comment("dropped")?;
/// w.processing_instruction("dropped", "")?;
/// w.namespace("p", "urn:x")?;
/// w.end_element()?;
/// w.end_document()?;
/// assert_eq!(w.into_sink(), [0x80, 0x01, 0x02, b'a', 0x00]);
/// # Ok::<(), exi::Error>(())
/// ```
///
/// Strict schema-informed: `<reading
/// unit="C"><temp>21</temp></reading>` (the grammar of [`GrammarBuilder`](crate::grammar::informed::GrammarBuilder)'s example). Every code
/// has one alternative except DocContent's, so only values take octets.
/// A refused event changes nothing.
///
/// ```
/// use exi::{Writer, WriterConfig, Options, Coding, Header, EventSink, ErrorKind, OwnedName};
/// use exi::grammar::{GrammarSet, informed::{Prod, Representation, IntegerRep}};
/// use exi::strings::{GlobalStrings, GlobalConfig};
/// const NS: &str = "urn:example:sensor:1";
/// let mut b = GrammarSet::builder();
/// let int = b.simple_type(None, Representation::Integer(IntegerRep::Signed));
/// let string = b.simple_type(None, Representation::String { charset: None });
/// let temp_type = b.simple_content_type(None, int);
/// let temp = b.element(OwnedName::new(NS, "temp"), temp_type, false);
/// let reading_type = b.complex_type(None, vec![
///     vec![Prod::At { name: OwnedName::new("", "unit"), ty: string, next: 1 }],
///     vec![Prod::Se { element: temp, next: 2 }],
///     vec![Prod::EE],
/// ]);
/// let reading = b.element(OwnedName::new(NS, "reading"), reading_type, false);
/// b.global(reading);
/// let set = b.build()?;
/// let strings = GlobalStrings::new(GlobalConfig::new())?;
/// let grammars = set.attach(&strings)?;
/// let strict = Options::builder().coding(Coding::ByteAligned).strict(true).build()?;
/// let mut w = Writer::new(Vec::new(), WriterConfig::new(strict, &grammars).header(Header::Bare { cookie: false }))?;
/// w.start_element((NS, "reading"))?;
/// let err = w.start_element(("urn:other", "x")).unwrap_err();     // undeclared
/// assert!(err.kind() == ErrorKind::Unencodable && !err.is_fatal());
/// let err = w.start_element((NS, "temp")).unwrap_err();            // unit must come first
/// assert_eq!(err.kind(), ErrorKind::Unencodable);
/// w.attribute("unit", "C")?;
/// w.start_element((NS, "temp"))?;
/// assert_eq!(w.text("warm").unwrap_err().kind(), ErrorKind::Unencodable);  // not an integer
/// w.text("21")?;                                                    // text parsed as the type
/// w.end_element()?;
/// w.end_element()?;
/// w.end_document()?;
/// // DocContent SE(reading) 0 of 2; "C" literal 3, 'C'; 21 as sign 0, magnitude 21.
/// assert_eq!(w.into_sink(), [0x80, 0x00, 0x03, b'C', 0x00, 0x15]);
/// # Ok::<(), exi::Error>(())
/// ```
///
/// Values and attributes strict grammars refuse, and a namespace declared too late.
///
/// ```
/// # #[cfg(feature = "xsd")] {
/// use exi::{Coding, ErrorKind, EventSink, Options, Preserve, Writer, WriterConfig};
/// use exi::grammar::GrammarSet;
/// # use exi::strings::{GlobalConfig, GlobalStrings};
/// const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
/// let set = GrammarSet::from_xsd(br#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">
///   <xs:complexType name="Base"><xs:sequence>
///     <xs:element name="v" type="xs:string" minOccurs="0"/>
///   </xs:sequence></xs:complexType>
///   <xs:complexType name="Sub"><xs:complexContent><xs:extension base="Base"/></xs:complexContent></xs:complexType>
///   <xs:element name="d" type="xs:decimal"/>
///   <xs:element name="f" type="xs:double"/>
///   <xs:element name="b" type="xs:base64Binary"/>
///   <xs:element name="t" type="xs:dateTime"/>
///   <xs:element name="n" type="xs:int" nillable="true"/>
///   <xs:element name="k" type="Base"/>
/// </xs:schema>"#)?;
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// let grammars = set.attach(&strings)?;
/// let strict = Options::builder().coding(Coding::ByteAligned).strict(true).build()?;
/// let writer = || Writer::new(Vec::new(), WriterConfig::new(strict.clone(), &grammars));
/// let text = |element: &str, text: &str| -> exi::Result<()> {
///     let mut w = writer()?;
///     w.start_element(element)?;
///     w.text(text)
/// };
/// let attr = |element: &str, name: (&str, &str), value: &str| -> exi::Result<()> {
///     let mut w = writer()?;
///     w.start_element(element)?;
///     w.attribute(name, value)?;
///     w.end_element()
/// };
/// let kind = |r: exi::Result<()>| r.unwrap_err().kind();
/// text("d", "1.5")?;
/// assert_eq!(kind(text("d", "one and a half")), ErrorKind::Unencodable);
/// assert_eq!(kind(text("f", "fast")), ErrorKind::Unencodable);
/// assert_eq!(kind(text("b", "not base64!")), ErrorKind::Unencodable);
/// assert_eq!(kind(text("t", "Tuesday")), ErrorKind::Unencodable);
/// attr("n", (XSI, "nil"), "true")?;
/// assert_eq!(kind(attr("n", (XSI, "nil"), "maybe")), ErrorKind::Unencodable);
/// assert_eq!(kind(attr("d", ("", "extra"), "1")), ErrorKind::Unencodable);   // undeclared
/// attr("k", (XSI, "type"), "Sub")?;
/// assert_eq!(kind(attr("k", (XSI, "type"), "p:Sub")), ErrorKind::Unencodable); // no prefix p
/// assert_eq!(kind(attr("k", (XSI, "type"), "Missing")), ErrorKind::Unencodable);
///
/// // With prefixes kept, a namespace must come before content.
/// let prefixes = Options::builder().coding(Coding::ByteAligned).preserve(Preserve::PREFIXES).build()?;
/// let schemaless = GrammarSet::schemaless();
/// let g = schemaless.attach(&strings)?;
/// let mut w = Writer::new(Vec::new(), WriterConfig::new(prefixes, &g))?;
/// w.start_element("a")?;
/// w.text("x")?;
/// assert_eq!(w.namespace("p", "urn:p").unwrap_err().kind(), ErrorKind::State);
/// # }
/// # Ok::<(), exi::Error>(())
/// ```
pub struct Writer<'g, S: Sink> {
    enc: BodyEncoder<FrameSink<S>>,
    cfg: WriterConfig<'g>,
    st: State<'g>,
    tables: SessionTables<'g>,
    name_cache: NameCache<16>,
    /// The header has been written.
    started: bool,
    poisoned: bool,
    /// A start tag not yet written: its SE was checked, its NS and AT
    /// events wait.
    pending: Option<Pending>,
    spare_attrs: Vec<(OwnedName, OwnedValue)>,
    tag_order: Vec<usize>,
    /// The innermost open element has had no content yet: attributes
    /// may still come.
    in_start: bool,
    /// With `Preserve.prefixes`: the prefix and URI of that element
    /// while no NS event has been marked `local_element_ns` for it.
    unmarked: Option<(String, String)>,
    /// Namespace bindings in scope, for QName values given as text:
    /// prefix, URI, depth.
    bindings: Vec<(String, String, u32)>,
    events: u64,
    /// A top-level element just ended (frames).
    frame_ready: bool,
    deviations: Option<Deviations>,
    /// Canonical EXI: text waiting for the next event, and for each
    /// open element whether it has had a child element and whether
    /// `xml:space="preserve"` is in scope.
    ctext: Option<CText>,
    canonical_elements: Vec<CanonicalElement>,
}

struct Pending {
    // A declared SE already carries its name when prefixes and SC are
    // off.
    name: Option<OwnedName>,
    term: Terminal,
    code: WriteCode,
    /// The declaration the element enters, when schema-informed.
    decl: Option<ElementId>,
    ns: Vec<(String, String)>,
    attrs: Vec<(OwnedName, OwnedValue)>,
}

fn state(detail: &'static str) -> crate::Error {
    err(ErrorKind::State, detail)
}

fn unencodable(detail: &'static str) -> crate::Error {
    err(ErrorKind::Unencodable, detail)
}

impl<'g, S: Sink> Writer<'g, S> {
    /// # Errors
    ///
    /// `ErrorKind::Arg` for an inconsistent configuration (frames
    /// without `fragment` and byte alignment); `ErrorKind::Unsupported`
    /// for a coding whose feature is not built (`bit-packed`,
    /// `compression`), or schema-informed grammars without `strict` but
    /// with `selfContained`; `ErrorKind::Schema` when the options'
    /// `schemaId` contradicts the grammars (nil with schema-informed
    /// grammars).
    ///
    /// ```
    /// use exi::{Coding, ErrorKind, Header, Options, Writer, WriterConfig};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// assert!(Writer::new(Vec::new(), WriterConfig::new(byte.clone(), &grammars)).is_ok());
    /// // Canonical EXI has no cookie and no compression.
    /// let cookie = WriterConfig::new(byte, &grammars).canonical(true).header(Header::Bare { cookie: true });
    /// assert_eq!(Writer::new(Vec::new(), cookie).err().unwrap().kind(), ErrorKind::Arg);
    /// # #[cfg(feature = "compression")] {
    /// let deflate = Options::builder().coding(Coding::Compression).build()?;
    /// let cfg = WriterConfig::new(deflate, &grammars).canonical(true);
    /// assert_eq!(Writer::new(Vec::new(), cfg).err().unwrap().kind(), ErrorKind::Arg);
    /// # }
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn new(sink: S, cfg: WriterConfig<'g>) -> Result<Self> {
        cfg.sequence.check_options(&cfg.options)?;
        check_options(&cfg.options, cfg.grammars)?;
        if cfg.canonical {
            if matches!(
                cfg.header,
                Header::WithOptions { cookie: true }
                    | Header::Bare { cookie: true }
            ) {
                return Err(err(
                    ErrorKind::Arg,
                    "canonical EXI has no cookie",
                ));
            }
            if cfg.options.coding() == Coding::Compression {
                return Err(err(
                    ErrorKind::Arg,
                    "canonical EXI does not use compression: use pre-compression",
                ));
            }
        }
        let (st, tables) = Self::new_session(&cfg);
        let cfg_counts = cfg.count_deviations;
        Ok(Writer {
            enc: Self::encoder(sink, &cfg),
            cfg,
            st,
            tables,
            name_cache: NameCache::new(),
            started: false,
            poisoned: false,
            pending: None,
            spare_attrs: Vec::new(),
            tag_order: Vec::new(),
            in_start: false,
            unmarked: None,
            bindings: Vec::new(),
            events: 0,
            frame_ready: false,
            deviations: if cfg_counts {
                Some(Deviations::default())
            } else {
                None
            },
            ctext: None,
            canonical_elements: Vec::new(),
        })
    }

    /// Starts a new stream with the same configuration and returns
    /// the old sink. Clears learned grammars, session tables, deviation
    /// counts, and any poisoned state.
    ///
    /// ```
    /// use exi::{Coding, EventSink, Options, Writer, WriterConfig};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let opts = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let mut writer = Writer::new(Vec::new(), WriterConfig::new(opts, &grammars))?;
    /// let write = |writer: &mut Writer<'_, Vec<u8>>| -> exi::Result<()> {
    ///     writer.start_element("reading")?;
    ///     writer.text("warm")?;
    ///     writer.end_element()?;
    ///     writer.end_document()
    /// };
    /// write(&mut writer)?;
    /// let first = writer.reset(Vec::new());
    /// assert_eq!(writer.position().event, 0);
    /// write(&mut writer)?;
    /// assert_eq!(writer.into_sink(), first);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn reset(&mut self, sink: S) -> S {
        let fresh = Self::encoder(sink, &self.cfg);
        let old = core::mem::replace(&mut self.enc, fresh);
        (self.st, self.tables) = Self::new_session(&self.cfg);
        self.name_cache = NameCache::new();
        self.started = false;
        self.poisoned = false;
        if let Some(mut p) = self.pending.take() {
            p.attrs.clear();
            self.spare_attrs = p.attrs;
        }
        self.in_start = false;
        self.unmarked = None;
        self.bindings.clear();
        self.events = 0;
        self.frame_ready = false;
        self.ctext = None;
        self.canonical_elements.clear();
        if let Some(d) = &mut self.deviations {
            *d = Deviations::default();
        }
        old.into_sink().sink
    }
    /// Starts a new stream with `grammars` and `sink`, returning the
    /// old sink. Clears learned grammars, session tables, deviation
    /// counts, and any poisoned state.
    ///
    /// # Errors
    ///
    /// `ErrorKind::Schema` or `ErrorKind::Unsupported` when the
    /// writer's options cannot be used with `grammars`; nothing is
    /// changed on error.
    ///
    /// ```
    /// use exi::{Coding, EventSink, Header, Options, OwnedName, Writer, WriterConfig};
    /// use exi::grammar::{GrammarSet, informed::Prod};
    /// # use exi::{strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut b1 = GrammarSet::builder();
    /// let e1 = b1.complex_type(None, vec![vec![Prod::EE]]);
    /// let a = b1.element(OwnedName::new("", "a"), e1, false);
    /// b1.global(a);
    /// let mut b2 = GrammarSet::builder();
    /// let e2 = b2.complex_type(None, vec![vec![Prod::EE]]);
    /// let b = b2.element(OwnedName::new("", "b"), e2, false);
    /// b2.global(b);
    /// let (s1, s2) = (b1.build()?, b2.build()?);
    /// let (g1, g2) = (s1.attach(&strings)?, s2.attach(&strings)?);
    ///
    /// let strict = Options::builder().coding(Coding::ByteAligned).strict(true).build()?;
    /// let cfg = WriterConfig::new(strict, &g1).header(Header::Bare { cookie: false });
    /// let mut w = Writer::new(Vec::new(), cfg)?;
    /// w.start_element("a")?;
    /// w.end_element()?;
    /// w.end_document()?;
    /// let first = w.reset_with_grammars(Vec::new(), &g2)?;
    /// w.start_element("b")?;
    /// w.end_element()?;
    /// w.end_document()?;
    /// assert_eq!(first, [0x80, 0x00]);
    /// assert_eq!(w.into_sink(), [0x80, 0x00]);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn reset_with_grammars(
        &mut self,
        sink: S,
        grammars: &'g Grammars<'g>,
    ) -> Result<S> {
        check_options(&self.cfg.options, grammars)?;
        self.cfg.grammars = grammars;
        Ok(self.reset(sink))
    }
}

impl<S: Sink> EventSink for Writer<'_, S> {
    fn event(&mut self, ev: &Event<'_>) -> Result<()> {
        self.guard(|w| w.handle(ev))
    }
}

impl<'g, S: Sink> Writer<'g, S> {
    fn new_session(cfg: &WriterConfig<'g>) -> (State<'g>, SessionTables<'g>) {
        engine::new_session(
            cfg.options.clone(),
            cfg.grammars,
            cfg.limits,
            SessionTables::new,
        )
    }

    fn guard<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T>,
    ) -> Result<T> {
        if self.poisoned {
            return Err(state("the writer is poisoned by an earlier error"));
        }
        let r = f(self);
        if let Err(e) = &r {
            if e.is_fatal() {
                self.poisoned = true;
            }
        }
        r
    }

    fn informed_non_strict(&self) -> bool {
        !self.cfg.options.strict()
            && matches!(
                self.st.stack.last().map(|f| f.kind),
                Some(engine::FrameKind::Informed { .. })
            )
    }
}
