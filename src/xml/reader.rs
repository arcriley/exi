// src/xml/reader.rs
//
// XML 1.0 text reader
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! # What it accepts
//!
//! | Area | Rule |
//! |---|---|
//! | Version | XML 1.0. `version="1.1"` is `ErrorKind::Unsupported`; any other version is `ErrorKind::Xml` |
//! | Encoding | UTF-8, with or without the byte order mark `EF BB BF`; UTF-16 with a byte order mark (`FF FE` little-endian, `FE FF` big-endian). Input without a byte order mark is UTF-8. A declared encoding must match (`UTF-8` or `UTF-16`, any letter case), otherwise `ErrorKind::Xml`; any other declared encoding is `ErrorKind::Unsupported` |
//! | Line ends | CR LF and a lone CR become LF before anything else is parsed |
//! | Characters | only XML `Char`: `#x9`, `#xA`, `#xD`, `#x20–#xD7FF`, `#xE000–#xFFFD`, `#x10000–#x10FFFF`; anything else, including in UTF-8 that is malformed, is `ErrorKind::Xml` |
//! | Names | element and attribute names are QNames: an NCName, or `prefix:local` with both NCNames. Entity, PI target and DOCTYPE names are Names |
//! | Namespaces | `xmlns="uri"` sets the default namespace for elements (`xmlns=""` removes it); `xmlns:p="uri"` binds `p`. Errors (`ErrorKind::Xml`): an undeclared prefix; `xmlns:p=""`; declaring the `xmlns` prefix; binding `xml` to any URI but `http://www.w3.org/XML/1998/namespace`, or that URI to any other prefix or as the default; binding `http://www.w3.org/2000/xmlns/` at all. Unprefixed attributes are in no namespace. The `xml` prefix is always bound |
//! | Attributes | `<` in a value is an error. Values are normalized: each literal tab, LF or CR becomes a space; character references keep the character they name; entity references are expanded (internal entities only). Attributes the internal subset declares with a type other than CDATA then also lose leading and trailing spaces, and runs of spaces become one. Two attributes with the same QName, or the same URI and local name, are an error |
//! | Character data | the text `]]>` outside a CDATA section is an error. CDATA sections are character data: EXI has no CDATA event |
//! | References | character references `&#n;` and `&#xh;` must name a `Char`; the five predefined entities `lt`, `gt`, `amp`, `apos`, `quot` |
//! | Comments | `--` inside a comment is an error, so is a comment ending `--->` |
//! | PIs | a target `xml` in any letter case is an error, except the XML declaration at the very start |
//! | Structure | one root element; comments, PIs and whitespace before and after it; a DOCTYPE only before it. Text other than whitespace outside the root is an error |
//!
//! # The DOCTYPE and entities
//!
//! The reader is a non-validating processor: it reads the internal
//! subset for entity declarations and attribute defaults and fetches
//! nothing.
//!
//! - **Internal general entities** are expanded under
//!   `EntityPolicy::Internal` (the default). The replacement text of
//!   every entity expanded, at every level of nesting, counts in bytes
//!   toward `Limits::max_expanded_bytes` for the whole document, and
//!   nesting counts toward `max_entity_depth`. Counting every level
//!   (not only the text that reaches the document) also bounds chains
//!   of entities that expand to nothing. This stops exponential
//!   ("billion laughs") and quadratic blowup. An entity that refers to
//!   itself, directly or not, is an error. The replacement text must be
//!   balanced: an element started in it ends in it.
//! - **Attribute defaults** declared in the internal subset are added
//!   to elements that lack the attribute, after the attributes given.
//! - **Parameter entities** are expanded only between declarations. A
//!   reference to a parameter entity the reader cannot read (an
//!   external one) means later declarations may depend on what it
//!   holds: after it, entity and attribute-list declarations are
//!   ignored, unless the document says `standalone="yes"`.
//! - **External entities and the external subset are never fetched.** A
//!   reference to an external parsed entity becomes an
//!   `EntityReference` event. A reference to an unparsed (NDATA) entity
//!   in content is an error.
//! - **Undeclared entities** are an error, except when the DOCTYPE has
//!   an external subset or an unread parameter entity reference:
//!   declarations may then be missing, and the reference becomes an
//!   `EntityReference` event.
//! - Under `EntityPolicy::PredefinedOnly`, a DOCTYPE that declares any
//!   entity is an error.
//! - With `report_doctype(true)` the DOCTYPE arrives as a `Doctype`
//!   event with its name, public and system ids and internal subset
//!   text.
//!
//! # Events
//!
//! `StartDocument`; then, in document order, `Doctype` (when reported),
//! `Comment` and `ProcessingInstruction` (when reported),
//! `StartElement`, one `Namespace` per declaration in the order
//! written, the element's `Attribute`s in the order written (then
//! defaults), `Characters`, `EntityReference`, `EndElement`; finally
//! `EndDocument`.
//!
//! - Adjacent character data, CDATA sections, character references and
//!   expanded entity text form one `Characters` event, ended by markup
//!   that is not a reference. A run longer than
//!   `Limits::max_value_chars` is `ErrorKind::Limit`.
//! - Whitespace inside the root element is reported like any text;
//!   whitespace outside it is not reported.
//! - The XML declaration is not an event.
//!
//! # Errors
//!
//! Well-formedness errors are `ErrorKind::Xml`, with `line` and
//! `column` (1-based, columns in characters) of the token that failed.
//! After any error the reader is poisoned.

use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::error::Position;
use crate::event::{Doctype, Event, EventMeta, NsDecl};
use crate::grammar::Grammars;
use crate::input::InputRing;
use crate::name::{GlobalName, Name};
use crate::stream::{EventSource, Step};
use crate::tables::{NameCache, SessionTables, ValueRules};
use crate::value::{Value, ValueFlags};
use crate::xml::chars::{
    is_char, is_name, is_name_char, is_name_start, is_ncname, is_space,
};
use crate::xml::{scan, whole};
use crate::{Error, ErrorKind, Limits, NameId, Result};

/// How entity references are treated (module documentation).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum EntityPolicy {
    /// Only the five predefined entities and character references.
    PredefinedOnly,
    /// Also internal general entities declared in the internal subset.
    #[default]
    Internal,
}

/// Configuration for an [`XmlReader`].
///
/// ```
/// use exi::xml::{XmlConfig, EntityPolicy};
/// let c = XmlConfig::new();
/// assert_eq!((c.get_entities(), c.get_report_doctype(), c.get_report_comments(), c.get_report_pis()),
///            (EntityPolicy::Internal, false, true, true));
/// ```
#[derive(Clone, Debug)]
pub struct XmlConfig {
    limits: Limits,
    entities: EntityPolicy,
    report_doctype: bool,
    report_comments: bool,
    report_pis: bool,
}

impl XmlConfig {
    ///
    /// ```
    /// use exi::xml::XmlConfig;
    /// let config = XmlConfig::new();
    /// assert!(config.get_report_comments());
    /// assert!(config.get_report_pis());
    /// assert!(!config.get_report_doctype());
    /// ```
    pub fn new() -> Self {
        XmlConfig {
            limits: Limits::new(),
            entities: EntityPolicy::Internal,
            report_doctype: false,
            report_comments: true,
            report_pis: true,
        }
    }
    ///
    /// ```
    /// use exi::{Step, xml::{XmlConfig, XmlReader}};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let mut r = XmlReader::<64>::new(XmlConfig::new().limits(exi::Limits::new().max_depth(1)), &grammars);
    /// r.feed(b"<a><b/></a>");
    /// r.end_input();
    /// loop {
    ///     match r.next() {
    ///         Ok(Step::Event(..)) => {}
    ///         Err(e) => { assert_eq!(e.kind(), exi::ErrorKind::Limit); break; }
    ///         other => panic!("expected a depth error, got {other:?}"),
    ///     }
    /// }
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn limits(self, l: Limits) -> Self {
        XmlConfig { limits: l, ..self }
    }
    ///
    /// ```
    /// use exi::xml::{EntityPolicy, XmlConfig};
    /// let config = XmlConfig::new().entities(EntityPolicy::PredefinedOnly);
    /// assert_eq!(config.get_entities(), EntityPolicy::PredefinedOnly);
    /// ```
    pub fn entities(self, p: EntityPolicy) -> Self {
        XmlConfig { entities: p, ..self }
    }
    /// Report the DOCTYPE as a `Doctype` event (default off; needed for
    /// `Preserve.dtd`).
    ///
    /// ```
    /// use exi::xml::XmlConfig;
    /// let config = XmlConfig::new();
    /// assert!(!config.get_report_doctype());
    /// let config = config.report_doctype(true);
    /// assert!(config.get_report_doctype());
    /// assert!(!config.report_doctype(false).get_report_doctype());
    /// ```
    pub fn report_doctype(self, on: bool) -> Self {
        XmlConfig { report_doctype: on, ..self }
    }
    ///
    /// ```
    /// use exi::xml::XmlConfig;
    /// assert!(!XmlConfig::new().report_comments(false).get_report_comments());
    /// ```
    pub fn report_comments(self, on: bool) -> Self {
        XmlConfig { report_comments: on, ..self }
    }
    ///
    /// ```
    /// use exi::xml::XmlConfig;
    /// assert!(!XmlConfig::new().report_pis(false).get_report_pis());
    /// ```
    pub fn report_pis(self, on: bool) -> Self {
        XmlConfig { report_pis: on, ..self }
    }
    ///
    /// ```
    /// use exi::xml::{EntityPolicy, XmlConfig};
    /// assert_eq!(XmlConfig::new().get_entities(), EntityPolicy::Internal);
    /// ```
    pub fn get_entities(&self) -> EntityPolicy {
        self.entities
    }
    ///
    /// ```
    /// use exi::xml::XmlConfig;
    /// assert!(XmlConfig::new().report_doctype(true).get_report_doctype());
    /// ```
    pub fn get_report_doctype(&self) -> bool {
        self.report_doctype
    }
    ///
    /// ```
    /// use exi::xml::XmlConfig;
    /// assert!(XmlConfig::new().get_report_comments());
    /// ```
    pub fn get_report_comments(&self) -> bool {
        self.report_comments
    }
    ///
    /// ```
    /// use exi::xml::XmlConfig;
    /// assert!(XmlConfig::new().get_report_pis());
    /// ```
    pub fn get_report_pis(&self) -> bool {
        self.report_pis
    }
}

impl Default for XmlConfig {
    fn default() -> Self {
        Self::new()
    }
}

/// Reads XML 1.0 text into events, through an input ring of `N` octets.
///
/// Setup used by the examples, and a helper that reads a whole document
/// into owned events.
///
/// ```
/// use exi::xml::{XmlReader, XmlConfig};
/// use exi::{Step, Event, OwnedEvent};
/// use exi::grammar::GrammarSet;
/// use exi::strings::{GlobalStrings, GlobalConfig};
/// let strings = GlobalStrings::new(GlobalConfig::new())?;
/// let set = GrammarSet::schemaless();
/// let grammars = set.attach(&strings)?;
/// let mut r: XmlReader = XmlReader::new(XmlConfig::new(), &grammars);
/// r.feed(br#"<svg xmlns="http://www.w3.org/2000/svg"><g/></svg>"#);
/// r.end_input();
/// assert!(matches!(r.next()?, Step::Event(Event::StartDocument, _)));
/// match r.next()? {
///     Step::Event(Event::StartElement(n), meta) => {
///         assert!(n.is("http://www.w3.org/2000/svg", "svg"));
///         assert!(n.id().is_none() && n.global().is_some());
///         assert_eq!(meta.depth, 1);
///     }
///     other => panic!("{other:?}"),
/// }
/// # Ok::<(), exi::Error>(())
/// ```
///
/// Text rules: line ends, CDATA, references, and `]]>`.
///
/// ```
/// # use exi::xml::{XmlReader, XmlConfig};
/// # use exi::{Step, OwnedEvent, OwnedValue, ErrorKind};
/// # use exi::grammar::GrammarSet;
/// # use exi::strings::{GlobalStrings, GlobalConfig};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// # let set = GrammarSet::schemaless();
/// # let grammars = set.attach(&strings)?;
/// let text = |xml: &[u8]| -> exi::Result<Vec<String>> {
///     let mut r: XmlReader = XmlReader::new(XmlConfig::new(), &grammars);
///     r.feed(xml);
///     r.end_input();
///     let mut out = Vec::new();
///     loop {
///         match r.next()? {
///             Step::Event(e, _) => if let OwnedEvent::Characters(OwnedValue::Str(s)) = e.to_owned() { out.push(s.into()) },
///             Step::End => return Ok(out),
///             Step::NeedInput => unreachable!(),
///         }
///     }
/// };
/// assert_eq!(text(b"<a>x\r\ny\rz</a>")?, ["x\ny\nz"]);
/// assert_eq!(text(b"<a>1<![CDATA[<2>]]>&amp;&#51;&#x34;</a>")?, ["1<2>&34"]);  // one event
/// assert_eq!(text(b"<a>&#x10FFFF;</a>")?, ["\u{10FFFF}"]);
/// assert_eq!(text(b"<a> </a>")?, [" "]);                      // whitespace inside the root
/// let err = |xml: &[u8]| text(xml).unwrap_err().kind();
/// assert_eq!(err(b"<a>]]></a>"), ErrorKind::Xml);
/// assert_eq!(err(b"<a>&#0;</a>"), ErrorKind::Xml);
/// assert_eq!(err(b"<a>&#xD800;</a>"), ErrorKind::Xml);
/// assert_eq!(err(b"<a>&nope;</a>"), ErrorKind::Xml);           // undeclared
/// assert_eq!(err(b"<a>\xFF</a>"), ErrorKind::Xml);             // malformed UTF-8
/// assert_eq!(err(b"<a>\x01</a>"), ErrorKind::Xml);             // not a Char
/// assert_eq!(err(b"<a/>text"), ErrorKind::Xml);                // text after the root
/// assert_eq!(err(b"<a/><b/>"), ErrorKind::Xml);                // two roots
/// # Ok::<(), exi::Error>(())
/// ```
///
/// Namespaces and attributes.
///
/// ```
/// # use exi::xml::{XmlReader, XmlConfig};
/// # use exi::{Step, ErrorKind};
/// # use exi::grammar::GrammarSet;
/// # use exi::strings::{GlobalStrings, GlobalConfig};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// # let set = GrammarSet::schemaless();
/// # let grammars = set.attach(&strings)?;
/// let check = |xml: &str| -> exi::Result<()> {
///     let mut r: XmlReader = XmlReader::new(XmlConfig::new(), &grammars);
///     r.feed(xml.as_bytes());
///     r.end_input();
///     loop { if let Step::End = r.next()? { return Ok(()); } }
/// };
/// let err = |xml: &str| check(xml).unwrap_err().kind();
/// assert_eq!(err(r#"<r xmlns:a="u" xmlns:b="u" a:x="1" b:x="2"/>"#), ErrorKind::Xml);  // same expanded name
/// assert_eq!(err(r#"<r x="1" x="2"/>"#), ErrorKind::Xml);
/// assert_eq!(err(r#"<p:r/>"#), ErrorKind::Xml);                                       // undeclared prefix
/// assert_eq!(err(r#"<r xmlns:p=""/>"#), ErrorKind::Xml);
/// assert_eq!(err(r#"<r xmlns:xml="urn:other"/>"#), ErrorKind::Xml);
/// assert_eq!(err(r#"<r xmlns:xmlns="urn:x"/>"#), ErrorKind::Xml);
/// assert_eq!(err(r#"<r a="<"/>"#), ErrorKind::Xml);
/// assert_eq!(err(r#"<a:b:c xmlns:a="u"/>"#), ErrorKind::Xml);                          // not a QName
/// assert!(check(r#"<r xmlns:xml="http://www.w3.org/XML/1998/namespace" xml:lang="en"/>"#).is_ok());
/// assert!(check(r#"<r xmlns="u"><s xmlns=""/></r>"#).is_ok());
/// # Ok::<(), exi::Error>(())
/// ```
///
/// Comments, PIs, the declaration, encodings and versions.
///
/// ```
/// # use exi::xml::{XmlReader, XmlConfig};
/// # use exi::{Step, ErrorKind, Event};
/// # use exi::grammar::GrammarSet;
/// # use exi::strings::{GlobalStrings, GlobalConfig};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// # let set = GrammarSet::schemaless();
/// # let grammars = set.attach(&strings)?;
/// let count = |xml: &[u8]| -> exi::Result<usize> {
///     let mut r: XmlReader = XmlReader::new(XmlConfig::new(), &grammars);
///     r.feed(xml);
///     r.end_input();
///     let mut n = 0;
///     loop { match r.next()? { Step::Event(..) => n += 1, Step::End => return Ok(n), Step::NeedInput => unreachable!() } }
/// };
/// let err = |xml: &[u8]| count(xml).unwrap_err().kind();
/// assert_eq!(count(b"<?xml version=\"1.0\"?><!--c--><?pi d?><a/>")?, 6);   // SD CM PI SE EE ED
/// assert_eq!(err(b"<a><!-- a -- b --></a>"), ErrorKind::Xml);
/// assert_eq!(err(b"<a><!-- x ---></a>"), ErrorKind::Xml);
/// assert_eq!(err(b"<a><?XmL x?></a>"), ErrorKind::Xml);
/// assert_eq!(err(b"<?xml version=\"1.1\"?><a/>"), ErrorKind::Unsupported);
/// assert_eq!(err(b"<?xml version=\"2.0\"?><a/>"), ErrorKind::Xml);
/// assert_eq!(err(b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a/>"), ErrorKind::Unsupported);
/// assert_eq!(err(b"<?xml version=\"1.0\" encoding=\"UTF-16\"?><a/>"), ErrorKind::Xml);  // bytes are UTF-8
/// assert_eq!(err(b" <?xml version=\"1.0\"?><a/>"), ErrorKind::Xml);   // the declaration must be first
/// // UTF-16 little-endian with a byte order mark, and UTF-8 with one:
/// let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain("<a/>".encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
/// assert_eq!(count(&utf16)?, 4);
/// assert_eq!(count(b"\xEF\xBB\xBF<a/>")?, 4);
/// # Ok::<(), exi::Error>(())
/// ```
///
/// Entities: expansion, limits, external references, defaults, and the
/// parameter-entity rule.
///
/// ```
/// # use exi::xml::{XmlReader, XmlConfig, EntityPolicy};
/// # use exi::{Step, ErrorKind, OwnedEvent, Limits};
/// # use exi::grammar::GrammarSet;
/// # use exi::strings::{GlobalStrings, GlobalConfig};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// # let set = GrammarSet::schemaless();
/// # let grammars = set.attach(&strings)?;
/// let events = |cfg: XmlConfig, xml: &str| -> exi::Result<Vec<OwnedEvent>> {
///     let mut r: XmlReader = XmlReader::new(cfg, &grammars);
///     r.feed(xml.as_bytes());
///     r.end_input();
///     let mut out = Vec::new();
///     loop { match r.next()? { Step::Event(e, _) => out.push(e.to_owned()), Step::End => return Ok(out), Step::NeedInput => unreachable!() } }
/// };
/// let ev = |xml: &str| events(XmlConfig::new(), xml);
/// let has = |v: &[OwnedEvent], e: &OwnedEvent| v.contains(e);
///
/// let lol = r#"<!DOCTYPE r [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;">
///   <!ENTITY c "&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;"><!ENTITY d "&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;">]><r>&d;&d;</r>"#;
/// // Expanded replacement text: 2 × 30 (d) + 20 × 30 (c) + 200 × 30 (b) + 2000 × 10 (a) = 26 660.
/// let small = XmlConfig::new().limits(Limits::new().max_expanded_bytes(26_659));
/// assert_eq!(events(small, lol).unwrap_err().kind(), ErrorKind::Limit);
/// let exact = XmlConfig::new().limits(Limits::new().max_expanded_bytes(26_660));
/// assert!(events(exact, lol).is_ok());                                  // exactly the limit
/// let shallow = XmlConfig::new().limits(Limits::new().max_entity_depth(3));
/// assert_eq!(events(shallow, lol).unwrap_err().kind(), ErrorKind::Limit); // d → c → b → a is 4
/// assert_eq!(ev(r#"<!DOCTYPE r [<!ENTITY a "&a;">]><r>&a;</r>"#).unwrap_err().kind(), ErrorKind::Xml);
/// assert_eq!(ev(r#"<!DOCTYPE r [<!ENTITY a "<x>">]><r>&a;</r>"#).unwrap_err().kind(), ErrorKind::Xml); // unbalanced
/// // Comments in the internal subset follow the same rules as in content.
/// assert_eq!(ev("<!DOCTYPE r [<!-- a -- b -->]><r/>").unwrap_err().kind(), ErrorKind::Xml);
/// assert_eq!(ev("<!DOCTYPE r [<!-- a --->]><r/>").unwrap_err().kind(), ErrorKind::Xml);
/// assert!(ev("<!DOCTYPE r [<!-- a - b -->]><r/>").is_ok());
///
/// let xxe = ev(r#"<!DOCTYPE r [<!ENTITY e SYSTEM "file:///etc/passwd">]><r>&e;</r>"#)?;
/// assert!(has(&xxe, &OwnedEvent::EntityReference("e".into())));        // reported, never fetched
///
/// let unicode = ev("<!DOCTYPE café [<!ENTITY mot 'été'>]><café>&mot;</café>")?;
/// assert!(unicode.iter().any(|e| matches!(e.as_event(), exi::Event::Characters(v) if v.as_str() == Some("été"))));
/// let defaults = ev(r#"<!DOCTYPE r [<!ATTLIST r lang CDATA "en" kind NMTOKEN " a ">]><r/>"#)?;
/// assert!(has(&defaults, &OwnedEvent::Attribute(exi::OwnedName::new("", "lang"), exi::OwnedValue::Str("en".into()))));
/// assert!(has(&defaults, &OwnedEvent::Attribute(exi::OwnedName::new("", "kind"), exi::OwnedValue::Str("a".into()))));
///
/// // After an unread parameter entity, later ATTLIST declarations are ignored...
/// let pe = r#"<!DOCTYPE r [<!ENTITY % ext SYSTEM "x.dtd">%ext;<!ATTLIST r lang CDATA "en">]><r/>"#;
/// assert!(ev(pe)?.iter().all(|e| !matches!(e, OwnedEvent::Attribute(..))));
/// // ...unless the document is standalone.
/// let standalone = format!("<?xml version=\"1.0\" standalone=\"yes\"?>{pe}");
/// assert!(ev(&standalone)?.iter().any(|e| matches!(e, OwnedEvent::Attribute(..))));
///
/// let only = XmlConfig::new().entities(EntityPolicy::PredefinedOnly);
/// assert_eq!(events(only, r#"<!DOCTYPE r [<!ENTITY a "x">]><r/>"#).unwrap_err().kind(), ErrorKind::Xml);
/// # Ok::<(), exi::Error>(())
/// ```
///
/// Positions, limits and partial input.
///
/// ```
/// # use exi::xml::{XmlReader, XmlConfig};
/// # use exi::{Step, ErrorKind, OwnedEvent, Limits};
/// # use exi::grammar::GrammarSet;
/// # use exi::strings::{GlobalStrings, GlobalConfig};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// # let set = GrammarSet::schemaless();
/// # let grammars = set.attach(&strings)?;
/// let read = |cfg: XmlConfig, chunks: &[&[u8]]| -> exi::Result<Vec<OwnedEvent>> {
///     let mut r: XmlReader = XmlReader::new(cfg, &grammars);
///     let mut out = Vec::new();
///     for (i, c) in chunks.iter().enumerate() {
///         let mut rest = *c;
///         loop {                                    // the ring takes what fits
///             rest = &rest[r.feed(rest)..];
///             if rest.is_empty() && i + 1 == chunks.len() { r.end_input(); }
///             loop { match r.next()? { Step::Event(e, _) => out.push(e.to_owned()), Step::NeedInput | Step::End => break } }
///             if rest.is_empty() { break; }
///         }
///     }
///     Ok(out)
/// };
/// let e = read(XmlConfig::new(), &[b"<r>\n  <a></b>\n</r>"]).unwrap_err();
/// assert_eq!((e.kind(), e.position().line, e.position().column), (ErrorKind::Xml, 2, 6)); // at </b>
///
/// let doc = "<r a=\"é\">x<b>😀</b><!--c--></r>".as_bytes();
/// let whole = read(XmlConfig::new(), &[doc])?;
/// for cut in 1..doc.len() {                                  // splits inside UTF-8 too
///     assert_eq!(read(XmlConfig::new(), &[&doc[..cut], &doc[cut..]])?, whole, "cut at {cut}");
/// }
///
/// let deep = "<a>".repeat(10_000) + &"</a>".repeat(10_000);   // no recursion
/// let cfg = XmlConfig::new().limits(Limits::new().max_depth(10_000));
/// assert!(read(cfg, &[deep.as_bytes()]).is_ok());
/// let cfg = XmlConfig::new().limits(Limits::new().max_depth(9_999));
/// assert_eq!(read(cfg, &[deep.as_bytes()]).unwrap_err().kind(), ErrorKind::Limit);
/// let cfg = XmlConfig::new().limits(Limits::new().max_attributes(1));
/// assert_eq!(read(cfg, &[b"<r a='1' b='2'/>"]).unwrap_err().kind(), ErrorKind::Limit);
/// let cfg = XmlConfig::new().limits(Limits::new().max_value_chars(3));
/// assert_eq!(read(cfg, &[b"<r>abcd</r>"]).unwrap_err().kind(), ErrorKind::Limit);
/// # Ok::<(), exi::Error>(())
/// ```
pub struct XmlReader<'g, const N: usize = 4096> {
    ring: InputRing<N>,
    cfg: XmlConfig,
    tables: SessionTables<'g>,
    enc: Enc,
    /// Decoded characters, line ends normalized, from `cur` on not yet
    /// parsed.
    text: Cow<'g, str>,
    cur: usize,
    line: u32,
    col: u32,
    bytes: u64,
    pending_cr: bool,
    decode_err: Option<Error>,
    ended: bool,
    started: bool,
    phase: XPhase,
    /// Nothing but the byte order mark has been read: an XML
    /// declaration may come.
    at_start: bool,
    standalone: bool,
    seen_doctype: bool,
    dtd: Dtd,
    stack: Vec<Open>,
    ns: Vec<(String, String)>,
    ents: Vec<Src>,
    expanded: u64,
    /// The character data run being collected, and where it started.
    chars: String,
    chars_len: u64,
    chars_pos: Position,
    chars_ready: bool,
    /// `]` characters just before the current point of a text run.
    brackets: u8,
    /// Next offset from the opening angle bracket and active quote on refill.
    partial_tag: Option<(usize, u8)>,
    /// Bytes after `cur` that a search for the end of a comment, PI,
    /// CDATA section or DOCTYPE has looked through: more input resumes
    /// the search there, not at the start of a long token.
    searched: usize,
    /// Where the DOCTYPE scan stopped for input, and whether it was in
    /// the internal subset.
    doctype_at: (usize, bool),
    /// One token may deliver a whole tag. Its spans live until the next token.
    pending: XEv,
    meta: EventMeta,
    /// Zero for the start element, then declarations, then attributes.
    field: usize,
    ev_buf: String,
    /// Scratch buffers reused across start tags.
    tag_buf: String,
    raw_attrs: Vec<AttrSpan>,
    resolved_attrs: Vec<(Ids, Span, ValSpan)>,
    ns_decls: Vec<(Span, Span)>,
    norm_open: Vec<String>,
    last_uri: u32,
    name_cache: NameCache,
    poisoned: bool,
    events: u64,
    /// The rest of a [`from_slice`](Self::from_slice) document that
    /// has not gone into the ring yet.
    rest: &'g [u8],
}

impl<'g, const N: usize> XmlReader<'g, N> {
    /// Names are numbered in session tables started from `grammars`'
    /// initial entries.
    ///
    /// ```
    /// use exi::{Step, xml::{XmlConfig, XmlReader}};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let mut r = XmlReader::<64>::new(XmlConfig::new(), &grammars);
    /// assert!(matches!(r.next()?, Step::Event(exi::Event::StartDocument, _)));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn new(cfg: XmlConfig, grammars: &'g Grammars<'g>) -> Self {
        let () = InputRing::<N>::VALID;
        let tables = SessionTables::new_for_reader(
            grammars.initial(),
            ValueRules::unbounded(),
            &cfg.limits,
        );
        XmlReader {
            ring: InputRing::new(),
            cfg,
            tables,
            enc: Enc::Unknown,
            text: Cow::Owned(String::new()),
            cur: 0,
            line: 1,
            col: 1,
            bytes: 0,
            pending_cr: false,
            decode_err: None,
            ended: false,
            started: false,
            phase: XPhase::Prolog,
            at_start: true,
            standalone: false,
            seen_doctype: false,
            dtd: Dtd::default(),
            stack: Vec::new(),
            ns: Vec::new(),
            ents: Vec::new(),
            expanded: 0,
            chars: String::new(),
            chars_len: 0,
            chars_pos: Position::default(),
            chars_ready: false,
            brackets: 0,
            partial_tag: None,
            searched: 0,
            doctype_at: (9, false),
            pending: XEv::None,
            meta: EventMeta::default(),
            field: 0,
            ev_buf: String::new(),
            tag_buf: String::new(),
            raw_attrs: Vec::new(),
            resolved_attrs: Vec::new(),
            ns_decls: Vec::new(),
            norm_open: Vec::new(),
            last_uri: 0,
            name_cache: NameCache::new(),
            poisoned: false,
            events: 0,
            rest: &[],
        }
    }

    /// A reader of a whole document in memory. It never needs input.
    /// UTF-8 is parsed where it lies when it is valid, has no CR to
    /// normalize, and fits the token limit; other input goes through
    /// the ring as if fed.
    ///
    /// ```
    /// use exi::{Event, Step, xml::{XmlConfig, XmlReader}};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let count = |xml: &[u8]| -> exi::Result<usize> {
    ///     let mut r = XmlReader::<64>::from_slice(XmlConfig::new(), &grammars, xml);
    ///     let mut n = 0;
    ///     while let Step::Event(e, _) = r.next()? {
    ///         n += usize::from(matches!(e, Event::Characters(_)));
    ///     }
    ///     Ok(n)
    /// };
    /// assert_eq!(count(b"<a>text</a>")?, 1);                  // borrowed
    /// let long = format!("<a>{}</a>\r\n", "x".repeat(200));
    /// assert_eq!(count(long.as_bytes())?, 1);                 // a CR, through a 64-byte ring
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn from_slice(
        cfg: XmlConfig,
        grammars: &'g Grammars<'g>,
        xml: &'g [u8],
    ) -> Self {
        let mut r = Self::new(cfg, grammars);
        let bytes = xml.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(xml);
        let text = (bytes.len() <= r.token_cap() && !bytes.contains(&b'\r'))
            .then(|| scan::xml_utf8(bytes))
            .flatten();
        match text {
            Some(text) => {
                r.text = Cow::Borrowed(text);
                r.enc = Enc::Utf8;
                r.bytes = xml.len() as u64;
                r.ended = true;
            }
            None => r.rest = xml,
        }
        r
    }

    /// Visits element boundaries at `depth` in a whole XML document,
    /// read as [`from_slice`](Self::from_slice) reads it.
    ///
    /// ```
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// use exi::xml::{XmlConfig, XmlReader};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let g = set.attach(&strings)?;
    /// let mut opened = 0;
    /// XmlReader::<4096>::visit_document(XmlConfig::new(), &g, b"<root/>", 1, |_, tag| {
    ///     opened += usize::from(tag.is_some());
    ///     Ok(())
    /// })?;
    /// assert_eq!(opened, 1);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn visit_document(
        cfg: XmlConfig,
        grammars: &'g Grammars<'g>,
        xml: &'g [u8],
        depth: u32,
        visit: impl FnMut(Name<'_>, Option<StartTag<'_>>) -> Result<()>,
    ) -> Result<()> {
        let mut r = Self::from_slice(cfg, grammars, xml);
        r.visit_elements(depth, visit).map(|_| ())
    }

    /// Reports complete element boundaries at `depth` (the root is 1).
    /// The callback receives `Some(tag)` on open and `None` on close, including
    /// both calls for an empty element. Descendants still undergo XML parsing.
    /// Refill after `NeedInput`. A callback error stops and poisons the reader.
    ///
    /// ```
    /// use exi::xml::{XmlConfig, XmlReader};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let mut r = XmlReader::<64>::new(XmlConfig::new(), &grammars);
    /// r.feed(b"<stream><message to='a'><body/></message></stream>");
    /// r.end_input();
    /// let mut count = 0;
    /// r.visit_elements(2, |name, tag| {
    ///     assert!(name.is("", "message"));
    ///     if let Some(tag) = tag {
    ///         assert_eq!(tag.attributes().next().unwrap().1, "a");
    ///     }
    ///     count += 1;
    ///     Ok(())
    /// })?;
    /// assert_eq!(count, 2);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn visit_elements(
        &mut self,
        depth: u32,
        mut visit: impl FnMut(Name<'_>, Option<StartTag<'_>>) -> Result<()>,
    ) -> Result<crate::Status> {
        loop {
            if let Some(status) = self.prepare()? {
                return Ok(status);
            }
            let (id, prefix, open) = match self.pending {
                XEv::SE(id, p, empty) => {
                    let selected = self.field == 0 && self.meta.depth == depth;
                    self.finish_tag(id, p, empty);
                    if !selected {
                        continue;
                    }
                    (id, p, true)
                }
                XEv::EE(id, p)
                    if depth.checked_sub(1) == Some(self.meta.depth) =>
                {
                    self.events += 1;
                    self.pending = XEv::None;
                    (id, p, false)
                }
                _ => {
                    self.events += 1;
                    self.pending = XEv::None;
                    continue;
                }
            };
            let name =
                xname(&self.tables, id, &self.ev_buf[prefix.0..prefix.1]);
            if let Err(error) = visit(name, open.then(|| self.tag(name))) {
                self.poisoned = true;
                return Err(error);
            }
        }
    }

    /// Visits all available events with their positions, in [`Self::next`] order.
    /// The callback borrows each field directly from the resolved tag.
    /// Refill after `NeedInput`. A callback error stops and poisons the reader.
    ///
    /// ```
    /// use exi::{Event, Status, xml::{XmlConfig, XmlReader}};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let g = set.attach(&strings)?;
    /// let mut r: XmlReader = XmlReader::new(XmlConfig::new(), &g);
    /// r.feed(b"<r a='1'/>");
    /// r.end_input();
    /// let mut count = 0;
    /// let status = r.visit(|event, meta| {
    ///     if let Event::Attribute(..) = event {
    ///         assert_eq!(meta.depth, 1);
    ///         count += 1;
    ///     }
    ///     Ok(())
    /// })?;
    /// assert_eq!((status, count), (Status::End, 1));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn visit(
        &mut self,
        mut visit: impl FnMut(&Event<'_>, &EventMeta) -> Result<()>,
    ) -> Result<crate::Status> {
        // Events the whole-document reader delivered before it left
        // the document to this one, which gives the same events.
        let mut skip = 0;
        if let Some((s, bytes)) = self.whole_text() {
            let opts = whole::Options {
                ignore_blanks: false,
                comments: self.cfg.report_comments,
                pis: self.cfg.report_pis,
                split_text: true,
                limits: self.cfg.limits,
            };
            let mut t = whole::Events::new(s, bytes, &mut visit);
            let read = t.read(opts);
            if let Some(error) = t.error {
                self.poisoned = true;
                return Err(error);
            }
            if read.is_some() {
                self.started = true;
                self.phase = XPhase::Done;
                self.events = t.events;
                self.bytes = bytes;
                (self.line, self.col) = t.end();
                return Ok(crate::Status::End);
            }
            skip = t.delivered;
        }
        let mut visit = |ev: &Event<'_>, meta: &EventMeta| {
            if skip > 0 {
                skip -= 1;
                return Ok(());
            }
            visit(ev, meta)
        };
        loop {
            if let Some(status) = self.prepare()? {
                return Ok(status);
            }
            let meta = self.meta;
            let result = match self.pending {
                XEv::SE(id, p, empty) if self.field == 0 => {
                    self.finish_tag(id, p, empty);
                    let name = xname(&self.tables, id, &self.ev_buf[p.0..p.1]);
                    self.tag(name).visit(&meta, &mut visit)
                }
                _ => visit(&self.take_event(), &meta),
            };
            if let Err(error) = result {
                self.poisoned = true;
                return Err(error);
            }
        }
    }

    /// Same contract as [`Reader::feed`](crate::Reader::feed).
    ///
    /// ```
    /// use exi::{Step, xml::{XmlConfig, XmlReader}};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let mut r = XmlReader::<64>::new(XmlConfig::new(), &grammars);
    /// assert_eq!(r.feed(b"<root/>"), 7);
    /// r.end_input();
    /// assert!(matches!(r.next()?, Step::Event(exi::Event::StartDocument, _)));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn feed(&mut self, data: &[u8]) -> usize {
        self.ring.feed(data)
    }
    ///
    /// ```
    /// use exi::{Step, xml::{XmlConfig, XmlReader}};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let mut r = XmlReader::<64>::new(XmlConfig::new(), &grammars);
    /// r.buffer()[..4].copy_from_slice(b"<a/>");
    /// r.commit(4);
    /// r.end_input();
    /// r.next()?;
    /// assert!(matches!(r.next()?, Step::Event(exi::Event::StartElement(_), _)));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn buffer(&mut self) -> &mut [u8] {
        self.ring.buffer()
    }
    ///
    /// ```
    /// use exi::{Step, xml::{XmlConfig, XmlReader}};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let mut r = XmlReader::<64>::new(XmlConfig::new(), &grammars);
    /// r.buffer()[..4].copy_from_slice(b"<a/>");
    /// r.commit(4);
    /// r.end_input();
    /// r.next()?;
    /// assert!(matches!(r.next()?, Step::Event(exi::Event::StartElement(_), _)));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn commit(&mut self, n: usize) {
        self.ring.commit(n);
    }
    ///
    /// ```
    /// use exi::{Step, xml::{XmlConfig, XmlReader}};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let mut r = XmlReader::<64>::new(XmlConfig::new(), &grammars);
    /// r.feed(b"<a");
    /// r.end_input();
    /// r.next()?;
    /// assert_eq!(r.next().unwrap_err().kind(), exi::ErrorKind::Xml);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn end_input(&mut self) {
        self.ended = true;
    }
    ///
    /// ```
    /// use exi::{Step, xml::{XmlConfig, XmlReader}};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let mut r = XmlReader::<64>::new(XmlConfig::new(), &grammars);
    /// r.feed(b"<root/>");
    /// r.end_input();
    /// assert!(matches!(r.next()?, Step::Event(exi::Event::StartDocument, _)));
    /// assert!(matches!(r.next()?, Step::Event(exi::Event::StartElement(_), _)));
    /// # Ok::<(), exi::Error>(())
    /// ```
    #[allow(clippy::should_implement_trait)] // events borrow the reader: not an Iterator
    pub fn next(&mut self) -> Result<Step<'_>> {
        self.step()
    }
    ///
    /// ```
    /// use exi::{Step, xml::{XmlConfig, XmlReader}};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let mut r = XmlReader::<64>::new(XmlConfig::new(), &grammars);
    /// assert_eq!(r.position().byte, 0);
    /// r.feed(b"<root>");
    /// r.next()?;
    /// assert!(matches!(r.next()?, Step::Event(exi::Event::StartElement(_), _)));
    /// assert_eq!(r.position().byte, 6);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn position(&self) -> Position {
        self.pos_now()
    }
    ///
    /// ```
    /// use exi::{Step, xml::{XmlConfig, XmlReader}};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let mut r = XmlReader::<64>::new(XmlConfig::new(), &grammars);
    /// r.feed(b"<root>");
    /// r.next()?;
    /// assert!(matches!(r.next()?, Step::Event(exi::Event::StartElement(_), _)));
    /// assert_eq!(r.depth(), 1);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn depth(&self) -> u32 {
        self.stack.len() as u32
    }
}

impl<const N: usize> EventSource for XmlReader<'_, N> {
    fn next(&mut self) -> Result<Step<'_>> {
        self.step()
    }
}

// =======================================================================================
// Implementation
// =======================================================================================

pub(crate) const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
pub(crate) const XMLNS_NS: &str = "http://www.w3.org/2000/xmlns/";

fn xml_err(detail: &'static str) -> Error {
    Error::new(ErrorKind::Xml, detail)
}

fn limit(detail: &'static str) -> Error {
    Error::new(ErrorKind::Limit, detail)
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Enc {
    Unknown,
    Utf8,
    Utf16Le,
    Utf16Be,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum XPhase {
    Prolog,
    Content,
    Epilog,
    /// ED queued.
    Done,
}

/// The replacement text of an entity being read.
struct Src {
    name: String,
    text: String,
    pos: usize,
    /// Open elements when the entity started: it must end with the same
    /// number.
    depth: usize,
}

#[derive(Clone, Debug)]
enum Entity {
    Internal(String),
    External,
    Unparsed,
}

#[derive(Clone, Debug)]
struct AttDef {
    name: String,
    cdata: bool,
    default: Option<String>,
}

#[derive(Default)]
struct Dtd {
    entities: Vec<(String, Entity)>,
    pes: Vec<(String, Entity)>,
    attlists: Vec<(String, Vec<AttDef>)>,
    has_external: bool,
    unread_pe: bool,
}

impl Dtd {
    fn entity(&self, name: &str) -> Option<&Entity> {
        self.entities.iter().find(|(n, _)| n == name).map(|(_, e)| e)
    }
    fn attdefs(&self, element: &str) -> &[AttDef] {
        self.attlists
            .iter()
            .find(|(n, _)| n == element)
            .map_or(&[], |(_, v)| v)
    }
}

type Span = (usize, usize);

/// Offsets in the input. A clean value needs no XML normalization.
#[derive(Clone, Copy)]
pub(crate) struct AttrSpan {
    pub(crate) name: Span,
    pub(crate) value: Span,
    pub(crate) clean: bool,
    pub(crate) declaration: bool,
}

impl AttrSpan {
    pub(crate) fn declared_prefix<'a>(&self, tag: &'a str) -> Result<&'a str> {
        let name = &tag[self.name.0..self.name.1];
        if name == "xmlns" {
            return Ok("");
        }
        name.strip_prefix("xmlns:")
            .filter(|p| is_ncname(p))
            .ok_or_else(|| xml_err("a namespace prefix that is not an NCName"))
    }
}

#[derive(Copy, Clone, Debug)]
enum ValSpan {
    Text(usize, usize),
    Ev(usize, usize),
}

// ----- Portable 8-byte SWAR helpers -----

const SWAR_LO: u64 = 0x0101_0101_0101_0101;
const SWAR_HI: u64 = 0x8080_8080_8080_8080;

#[inline]
fn has_zero(w: u64) -> u64 {
    w.wrapping_sub(SWAR_LO) & !w & SWAR_HI
}

#[inline]
fn has_byte(w: u64, b: u8) -> u64 {
    has_zero(w ^ (SWAR_LO * b as u64))
}

/// Exact per-lane equality mask for 7-bit ASCII word `w` (`w & SWAR_HI == 0`)
/// and 7-bit byte `b < 0x80`. Never borrows across lanes.
#[inline]
fn eq_ascii(w: u64, b: u8) -> u64 {
    let x = w ^ (SWAR_LO * b as u64);
    !((x | SWAR_HI).wrapping_sub(SWAR_LO)) & SWAR_HI
}

/// Length of the leading run of valid ASCII XML bytes excluding `\r`:
/// `(0x20..0x80) | '\t' | '\n'`.
#[inline]
fn scan_ascii_xml_run(slice: &[u8]) -> usize {
    let mut i = 0;
    let len = slice.len();
    while i + 8 <= len {
        let w = u64::from_ne_bytes(slice[i..i + 8].try_into().unwrap());
        if (w & SWAR_HI) != 0 {
            break;
        }
        // Every byte is < 0x80, so adding 0x60 sets bit 7 iff byte >= 0x20
        // with no cross-lane carry (max 0x7F + 0x60 = 0xDF).
        let ctrl = !(w + 0x6060_6060_6060_6060) & SWAR_HI;
        if ctrl != 0 {
            let bad = ctrl & !eq_ascii(w, b'\n') & !eq_ascii(w, b'\t');
            if bad != 0 {
                break;
            }
        }
        i += 8;
    }
    while i < len {
        let c = slice[i];
        if (0x20..0x80).contains(&c) || c == b'\t' || c == b'\n' {
            i += 1;
        } else {
            break;
        }
    }
    i
}

#[inline]
fn lookup_uri_id(
    tables: &mut SessionTables<'_>,
    last_uri: &mut u32,
    uri: &str,
) -> Result<u32> {
    if uri.is_empty() {
        return Ok(0);
    }
    if *last_uri != 0 && tables.uri_str(*last_uri) == Some(uri) {
        return Ok(*last_uri);
    }
    let u = match tables.find_uri_str(uri) {
        Some(u) => u,
        None => tables.add_uri(uri)?,
    };
    *last_uri = u;
    Ok(u)
}

/// A name's number in the session tables, which tells attributes apart,
/// and its global ids, which give its strings without going through the
/// session.
type Ids = (NameId, GlobalName);

#[inline]
fn lookup_name_id(
    tables: &mut SessionTables<'_>,
    cache: &mut NameCache,
    owner: Option<NameId>,
    uri: u32,
    local: &str,
) -> Result<Ids> {
    if let Some(ids) = cache.find(tables, owner, uri, local) {
        return Ok(ids);
    }
    let id = NameId { uri, local: tables.add_local(uri, local)? };
    match (tables.uri_at(false, uri), tables.local_at(false, uri, id.local)) {
        (Some(uri), Some(local)) => Ok((id, GlobalName { uri, local })),
        _ => Err(Error::new(
            ErrorKind::Internal,
            "a name just added is missing",
        )),
    }
}

struct Open {
    id: Ids,
    prefix: Option<Box<str>>,
    ns_mark: usize,
}

#[derive(Debug)]
enum XEv {
    None,
    SD,
    ED,
    SE(Ids, Span, bool),
    EE(Ids, Span),
    CH,
    Text(Span),
    CM(Span),
    PI(Span, Span),
    DT(Span, Span, Span, Span),
    ER(Span),
}

/// Borrowed namespace declarations and attributes of an opening tag.
/// See [`XmlReader::visit_elements`] for a complete example.
pub struct StartTag<'a> {
    name: Name<'a>,
    declarations: &'a [(Span, Span)],
    attrs: &'a [(Ids, Span, ValSpan)],
    tables: &'a SessionTables<'a>,
    text: &'a str,
    scratch: &'a str,
}

impl<'a> StartTag<'a> {
    fn visit(
        &self,
        meta: &EventMeta,
        visit: &mut impl FnMut(&Event<'_>, &EventMeta) -> Result<()>,
    ) -> Result<()> {
        visit(&Event::StartElement(self.name), meta)?;
        for ns in self.namespaces() {
            visit(&Event::Namespace(ns), meta)?;
        }
        for (name, value) in self.attributes() {
            visit(&Event::Attribute(name, Value::Str(value)), meta)?;
        }
        Ok(())
    }

    /// Namespace declarations in document order.
    pub fn namespaces(&self) -> impl Iterator<Item = NsDecl<'a>> + '_ {
        self.declarations.iter().map(|&d| self.namespace(d))
    }

    fn namespace(&self, (p, u): (Span, Span)) -> NsDecl<'a> {
        let prefix = &self.scratch[p.0..p.1];
        let uri = &self.scratch[u.0..u.1];
        NsDecl {
            prefix,
            uri,
            local_element_ns: prefix == self.name.prefix().unwrap_or("")
                && uri == self.name.uri(),
        }
    }

    /// Attributes with resolved names and normalized values.
    pub fn attributes(&self) -> impl Iterator<Item = (Name<'_>, &str)> {
        self.attrs.iter().map(|&(id, p, v)| {
            let name = xname(self.tables, id, &self.scratch[p.0..p.1]);
            let value = match v {
                ValSpan::Text(a, b) => &self.text[a..b],
                ValSpan::Ev(a, b) => &self.scratch[a..b],
            };
            (name, value)
        })
    }
}

/// What one parsing step did.
enum P {
    Again,
    Produced,
    Need,
}

/// Cursor shared by the streaming reader and the whole-document builder.
pub(crate) struct Cur<'a> {
    pub(crate) s: &'a str,
    pub(crate) i: usize,
}

impl<'a> Cur<'a> {
    #[inline]
    pub(crate) fn rest(&self) -> &'a str {
        &self.s[self.i..]
    }
    fn done(&self) -> bool {
        self.i >= self.s.len()
    }
    #[inline]
    pub(crate) fn ws(&mut self) -> bool {
        let start = self.i;
        while matches!(
            self.s.as_bytes().get(self.i),
            Some(b' ' | b'\t' | b'\n' | b'\r')
        ) {
            self.i += 1;
        }
        self.i != start
    }

    #[inline]
    pub(crate) fn eat(&mut self, lit: &str) -> bool {
        if self.s.as_bytes()[self.i..].starts_with(lit.as_bytes()) {
            self.i += lit.len();
            true
        } else {
            false
        }
    }

    #[inline]
    fn name_span(&mut self) -> Option<Span> {
        // XML 1.0 §2.3. The first byte must be a NameStartChar.
        const START: u8 = 2;
        static CLASS: [u8; 256] = {
            let mut table = [0; 256];
            let mut i = 0;
            while i < 128 {
                let b = i as u8;
                if b.is_ascii_alphabetic() || matches!(b, b'_' | b':') {
                    table[i] = START;
                } else if b.is_ascii_digit() || matches!(b, b'-' | b'.') {
                    table[i] = 1;
                }
                i += 1;
            }
            table
        };
        let start = self.i;
        let bytes = self.s.as_bytes();
        let &first = bytes.get(start)?;
        if first.is_ascii() && CLASS[first as usize] != START {
            return None;
        }
        let mut end = start;
        while end < bytes.len() && CLASS[bytes[end] as usize] != 0 {
            end += 1;
        }
        if matches!(bytes.get(end), Some(0x80..)) {
            let tail = &self.s[end..];
            if end == start && !tail.starts_with(is_name_start) {
                return None;
            }
            end += tail.find(|c| !is_name_char(c)).unwrap_or(tail.len());
        }
        self.i = end;
        Some((start, end))
    }
    fn name(&mut self) -> Option<&'a str> {
        let (a, b) = self.name_span()?;
        Some(&self.s[a..b])
    }
    /// Reads a complete start tag from decoded input. Attribute spans stay
    /// valid until the tag's events have been delivered.
    #[inline]
    pub(crate) fn start_tag(
        &mut self,
        attrs: &mut Vec<AttrSpan>,
    ) -> Result<(Span, bool)> {
        let name = self
            .name_span()
            .ok_or_else(|| xml_err("a start tag without a name"))?;
        loop {
            let spaced = self.ws();
            if self.eat(">") {
                return Ok((name, false));
            }
            if self.eat("/>") {
                return Ok((name, true));
            }
            if !spaced {
                return Err(xml_err(
                    "attributes must be separated by white space",
                ));
            }
            let attr = self
                .name_span()
                .ok_or_else(|| xml_err("a malformed attribute"))?;
            self.ws();
            if !self.eat("=") {
                return Err(xml_err("an attribute without a value"));
            }
            self.ws();
            let bytes = &self.s.as_bytes()[self.i..];
            let Some(&quote @ (b'\'' | b'"')) = bytes.first() else {
                return Err(xml_err("an attribute value without quotes"));
            };
            let value = &bytes[1..];
            let stop =
                scan::find_any(value, [quote, b'<', b'&', b'\t', b'\n']);
            let clean = value.get(stop) == Some(&quote);
            let end = if clean {
                stop
            } else {
                stop + scan::find_any(&value[stop..], [quote])
            };
            if end == value.len() {
                return Err(xml_err("an attribute value without quotes"));
            }
            // Ordinary attributes are checked once, by expanded name.
            let spelling = &self.s.as_bytes()[attr.0..attr.1];
            let declaration =
                spelling == b"xmlns" || spelling.starts_with(b"xmlns:");
            if declaration
                && attrs.iter().any(|a| {
                    &self.s.as_bytes()[a.name.0..a.name.1] == spelling
                })
            {
                return Err(xml_err("an attribute given twice"));
            }
            let start = self.i + 1;
            attrs.push(AttrSpan {
                name: attr,
                value: (start, start + end),
                clean,
                declaration,
            });
            self.i = start + end + 1;
        }
    }

    fn quoted_span(&mut self) -> Option<Span> {
        let r = self.rest();
        let bytes = r.as_bytes();
        let q = *bytes.first().filter(|&&b| b == b'"' || b == b'\'')?;
        let end = scan::find_any(&bytes[1..], [q]);
        if end == bytes.len() - 1 {
            return None;
        }
        let start = self.i + 1;
        self.i += end + 2;
        Some((start, start + end))
    }
    fn quoted(&mut self) -> Option<&'a str> {
        let (a, b) = self.quoted_span()?;
        Some(&self.s[a..b])
    }
    pub(crate) fn until(&mut self, lit: &str) -> Option<&'a str> {
        let r = self.rest();
        let end = r.find(lit)?;
        self.i += end + lit.len();
        Some(&r[..end])
    }
    /// Skips to the `>` that ends a declaration, past quoted text.
    fn skip_decl(&mut self) -> Option<()> {
        loop {
            let c = self.rest().chars().next()?;
            match c {
                '"' | '\'' => {
                    self.quoted()?;
                }
                '>' => {
                    self.i += 1;
                    return Some(());
                }
                _ => self.i += c.len_utf8(),
            }
        }
    }
}

pub(crate) fn xml_decl(data: &str, utf16: bool) -> Result<bool> {
    let mut c = Cur { s: data, i: 0 };
    fn attr<'a>(c: &mut Cur<'a>, name: &str) -> Result<Option<&'a str>> {
        let save = c.i;
        c.ws();
        if !c.eat(name) {
            c.i = save;
            return Ok(None);
        }
        c.ws();
        if !c.eat("=") {
            return Err(xml_err("a malformed XML declaration"));
        }
        c.ws();
        c.quoted()
            .map(Some)
            .ok_or_else(|| xml_err("a malformed XML declaration"))
    }
    let version = attr(&mut c, "version")?
        .ok_or_else(|| xml_err("an XML declaration without a version"))?;
    let encoding = attr(&mut c, "encoding")?;
    let standalone = attr(&mut c, "standalone")?;
    c.ws();
    if !c.done() {
        return Err(xml_err("a malformed XML declaration"));
    }
    match version {
        "1.0" => {}
        "1.1" => {
            return Err(Error::new(ErrorKind::Unsupported, "XML 1.1"));
        }
        _ => return Err(xml_err("an XML version other than 1.0")),
    }
    if let Some(e) = encoding {
        let declared_utf16 = e.eq_ignore_ascii_case("utf-16");
        if !declared_utf16 && !e.eq_ignore_ascii_case("utf-8") {
            return Err(Error::new(
                ErrorKind::Unsupported,
                "an encoding other than UTF-8 and UTF-16",
            ));
        }
        if declared_utf16 != utf16 {
            return Err(xml_err(
                "the declared encoding does not match the octets",
            ));
        }
    }
    match standalone {
        None | Some("no") => Ok(false),
        Some("yes") => Ok(true),
        Some(_) => Err(xml_err("standalone must be yes or no")),
    }
}

/// Replaces character references in an entity value.
fn expand_char_refs(s: &str) -> Result<String> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("&#") {
        out.push_str(&rest[..i]);
        let end = rest[i..]
            .find(';')
            .ok_or_else(|| xml_err("an unterminated character reference"))?;
        out.push(char_ref(&rest[i + 2..i + end])?);
        rest = &rest[i + end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// The character of a reference body: `123` or `x7B`.
fn char_ref(body: &str) -> Result<char> {
    let v = match body.strip_prefix('x') {
        Some(h)
            if !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit()) =>
        {
            u32::from_str_radix(h, 16).ok()
        }
        None if !body.is_empty()
            && body.bytes().all(|b| b.is_ascii_digit()) =>
        {
            body.parse().ok()
        }
        _ => None,
    };
    v.and_then(char::from_u32).filter(|c| is_char(*c)).ok_or_else(|| {
        xml_err("a character reference to something that is not a Char")
    })
}

pub(crate) fn reference_char(name: &str) -> Result<Option<char>> {
    if let Some(num) = name.strip_prefix('#') {
        return char_ref(num).map(Some);
    }
    Ok(Some(match name {
        "lt" => '<',
        "gt" => '>',
        "amp" => '&',
        "apos" => '\'',
        "quot" => '"',
        _ => return Ok(None),
    }))
}

pub(crate) fn normalize_attribute<'a>(
    raw: &str,
    out: &'a mut String,
    limits: &Limits,
) -> Result<&'a str> {
    out.clear();
    normalize_into(
        &Dtd::default(),
        limits,
        &mut 0,
        raw,
        out,
        &mut Vec::new(),
    )?;
    Ok(out)
}

/// Attribute value normalization (XML 1.0 §3.3.3), with references
/// expanded.
fn normalize_into(
    dtd: &Dtd,
    limits: &Limits,
    expanded: &mut u64,
    raw: &str,
    out: &mut String,
    open: &mut Vec<String>,
) -> Result<()> {
    let mut rest = raw;
    while !rest.is_empty() {
        let i = scan::find_any(rest.as_bytes(), *b"&<\t\n\r");
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(c) = rest.chars().next() else { break };
        match c {
            '<' => return Err(xml_err("< in an attribute value")),
            '\t' | '\n' | '\r' => {
                out.push(' ');
                rest = &rest[1..];
            }
            _ => {
                let end = rest
                    .find(';')
                    .ok_or_else(|| xml_err("an unterminated reference"))?;
                let body = &rest[1..end];
                if let Some(c) = reference_char(body)? {
                    out.push(c);
                } else {
                    match dtd.entity(body) {
                        Some(Entity::Internal(text)) => {
                            if open.iter().any(|n| n == body) {
                                return Err(xml_err(
                                    "an entity that refers to itself",
                                ));
                            }
                            if open.len()
                                >= limits.get_max_entity_depth() as usize
                            {
                                return Err(limit(
                                    "entities nested deeper than max_entity_depth",
                                ));
                            }
                            *expanded += text.len() as u64;
                            if *expanded > limits.get_max_expanded_bytes() {
                                return Err(limit(
                                    "entity expansion beyond max_expanded_bytes",
                                ));
                            }
                            open.push(body.into());
                            normalize_into(
                                dtd, limits, expanded, text, out, open,
                            )?;
                            open.pop();
                        }
                        Some(_) => {
                            return Err(xml_err(
                                "an external or unparsed entity in an attribute value",
                            ));
                        }
                        None => {
                            return Err(xml_err("an undeclared entity"));
                        }
                    }
                }
                rest = &rest[end + 1..];
            }
        }
    }
    Ok(())
}

fn lookup_ns<'a, S: AsRef<str>>(
    ns: &'a [(S, S)],
    prefix: &str,
) -> Option<&'a str> {
    if prefix == "xml" {
        return Some(XML_NS);
    }
    match ns.iter().rev().find(|(p, _)| p.as_ref() == prefix) {
        Some((_, u)) => Some(u.as_ref()),
        None if prefix.is_empty() => Some(""),
        None => None,
    }
}


/// Splits a name already validated by `Cur::name_span` (or `is_name`) into
/// `(prefix, local)`.
#[inline]
pub(crate) fn split_qname(q: &str) -> Result<(&str, &str)> {
    match q.as_bytes().iter().position(|&b| b == b':') {
        None => Ok(("", q)),
        Some(i) => {
            let p = &q[..i];
            let l = &q[i + 1..];
            if !p.is_empty()
                && !l.is_empty()
                && !l.as_bytes().contains(&b':')
                && l.chars().next().is_some_and(is_name_start)
            {
                Ok((p, l))
            } else {
                Err(xml_err("a name that is not a QName"))
            }
        }
    }
}

impl<'g, const N: usize> XmlReader<'g, N> {
    fn pos_now(&self) -> Position {
        Position {
            byte: self.bytes,
            bit: 0,
            event: self.events,
            line: self.line,
            column: self.col,
        }
    }

    // ----- Input: bytes to characters -----

    fn push_ev_str(&mut self, s: &str) -> Span {
        if s.is_empty() {
            return (0, 0);
        }
        let start = self.ev_buf.len();
        self.ev_buf.push_str(s);
        (start, self.ev_buf.len())
    }

    /// Decodes the ring into `text`, stopping at a malformed or
    /// forbidden character (kept in `decode_err` until the parser
    /// reaches it).
    fn decode_input(&mut self) {
        #[inline]
        fn push_char(text: &mut String, pending_cr: &mut bool, c: char) {
            if *pending_cr {
                *pending_cr = false;
                text.push('\n');
                if c == '\n' {
                    return;
                }
            }
            if c == '\r' {
                *pending_cr = true;
            } else {
                text.push(c);
            }
        }
        if self.decode_err.is_some() {
            return;
        }
        if self.ring.is_empty() {
            if self.ended && self.pending_cr {
                self.pending_cr = false;
                self.text.to_mut().push('\n');
            }
            return;
        }
        let (a, b) = self.ring.filled();
        let total = a.len() + b.len();
        let byte_at = |idx: usize| -> u8 {
            if idx < a.len() { a[idx] } else { b[idx - a.len()] }
        };
        let mut i = 0;
        if self.enc == Enc::Unknown {
            let mut head = [0u8; 3];
            let hlen = total.min(3);
            for (k, slot) in head[..hlen].iter_mut().enumerate() {
                *slot = byte_at(k);
            }
            let p = &head[..hlen];
            let bom_prefix =
                [&[0xEF, 0xBB, 0xBF][..], &[0xFF, 0xFE], &[0xFE, 0xFF]]
                    .iter()
                    .any(|bom| bom.starts_with(p) || p.starts_with(bom));
            if !self.ended && total < 3 && bom_prefix {
                return;
            }
            if p.starts_with(&[0xEF, 0xBB, 0xBF]) {
                self.enc = Enc::Utf8;
                i = 3;
            } else if p.starts_with(&[0xFF, 0xFE]) {
                self.enc = Enc::Utf16Le;
                i = 2;
            } else if p.starts_with(&[0xFE, 0xFF]) {
                self.enc = Enc::Utf16Be;
                i = 2;
            } else {
                self.enc = Enc::Utf8;
            }
        }
        let text = self.text.to_mut();
        text.reserve(total - i);
        while i < total {
            match self.enc {
                Enc::Utf8 | Enc::Unknown => {
                    if !self.pending_cr {
                        let slice = if i < a.len() {
                            &a[i..]
                        } else {
                            &b[i - a.len()..]
                        };
                        let run = scan_ascii_xml_run(slice);
                        if run > 0 {
                            // SAFETY: every byte in `slice[..run]` is 7-bit ASCII.
                            text.push_str(unsafe {
                                core::str::from_utf8_unchecked(&slice[..run])
                            });
                            i += run;
                            continue;
                        }
                    }
                    let b0 = byte_at(i);
                    let n = match b0 {
                        0x00..=0x7F => 1,
                        0xC2..=0xDF => 2,
                        0xE0..=0xEF => 3,
                        0xF0..=0xF4 => 4,
                        _ => 0,
                    };
                    if n == 0 {
                        self.decode_err = Some(xml_err("malformed UTF-8"));
                        break;
                    }
                    if i + n > total {
                        if self.ended {
                            self.decode_err = Some(xml_err(
                                "malformed UTF-8 at the end of the input",
                            ));
                        }
                        break;
                    }
                    let c = if n == 1 {
                        b0 as char
                    } else {
                        let mut buf = [0u8; 4];
                        for (k, slot) in buf[..n].iter_mut().enumerate() {
                            *slot = byte_at(i + k);
                        }
                        match core::str::from_utf8(&buf[..n]) {
                            Ok(s) => s.chars().next().expect("one character"),
                            Err(_) => {
                                self.decode_err =
                                    Some(xml_err("malformed UTF-8"));
                                break;
                            }
                        }
                    };
                    if !is_char(c) {
                        self.decode_err =
                            Some(xml_err("a character outside XML Char"));
                        break;
                    }
                    push_char(text, &mut self.pending_cr, c);
                    i += n;
                }
                Enc::Utf16Le | Enc::Utf16Be => {
                    let unit = |j: usize| -> Option<u16> {
                        if j + 2 > total {
                            return None;
                        }
                        let (p0, p1) = (byte_at(j), byte_at(j + 1));
                        Some(if self.enc == Enc::Utf16Le {
                            u16::from_le_bytes([p0, p1])
                        } else {
                            u16::from_be_bytes([p0, p1])
                        })
                    };
                    let Some(u) = unit(i) else {
                        if self.ended {
                            self.decode_err = Some(xml_err(
                                "an odd number of octets in UTF-16",
                            ));
                        }
                        break;
                    };
                    let (c, n) = if (0xD800..0xDC00).contains(&u) {
                        let Some(l) = unit(i + 2) else {
                            if self.ended {
                                self.decode_err = Some(xml_err(
                                    "a lone surrogate in UTF-16",
                                ));
                            }
                            break;
                        };
                        match char::decode_utf16([u, l]).next() {
                            Some(Ok(c)) => (c, 4),
                            _ => {
                                self.decode_err = Some(xml_err(
                                    "a lone surrogate in UTF-16",
                                ));
                                break;
                            }
                        }
                    } else {
                        match char::from_u32(u as u32) {
                            Some(c) => (c, 2),
                            None => {
                                self.decode_err = Some(xml_err(
                                    "a lone surrogate in UTF-16",
                                ));
                                break;
                            }
                        }
                    };
                    if !is_char(c) {
                        self.decode_err =
                            Some(xml_err("a character outside XML Char"));
                        break;
                    }
                    push_char(text, &mut self.pending_cr, c);
                    i += n;
                }
            }
        }
        self.ring.consume(i);
        self.bytes += i as u64;
        if self.ended && self.ring.is_empty() && self.pending_cr {
            self.pending_cr = false;
            text.push('\n');
        }
    }

    // ----- Sources -----

    /// The text the parser reads now, and whether no more will come
    /// after it.
    fn peek(&self) -> (&str, bool) {
        match self.ents.last() {
            Some(e) => (&e.text[e.pos..], true),
            None => {
                let fin =
                    self.ended && self.ring.is_empty() && !self.pending_cr;
                (&self.text[self.cur..], fin || self.decode_err.is_some())
            }
        }
    }

    fn adv(&mut self, n: usize) {
        self.searched = 0;
        self.doctype_at = (9, false);
        if let Some(e) = self.ents.last_mut() {
            e.pos += n;
            return;
        }
        let end = self.cur + n;
        let mut bytes = &self.text.as_bytes()[self.cur..end];
        self.cur = end;
        let mut col = self.col;
        while let Some(word) = bytes.first_chunk::<8>() {
            let w = u64::from_ne_bytes(*word);
            if (w & SWAR_HI) | has_byte(w, b'\n') != 0 {
                break;
            }
            col += 8;
            bytes = &bytes[8..];
        }
        // Input is validated. Each UTF-8 leading byte starts one column.
        for &b in bytes {
            if b == b'\n' {
                self.line += 1;
                col = 1;
            } else {
                col += u32::from(b & 0xc0 != 0x80);
            }
        }
        self.col = col;
    }

    /// Reclaim the parsed prefix only after all spans have been delivered.
    /// The whole document, when it came from
    /// [`from_slice`](Self::from_slice) and none of it has been read:
    /// what `whole::Events` may read instead, and its length in bytes.
    fn whole_text(&self) -> Option<(&'g str, u64)> {
        if self.poisoned
            || self.started
            || self.cur != 0
            || !whole::within(&self.cfg.limits)
        {
            return None;
        }
        match self.text {
            Cow::Borrowed(s) if self.rest.is_empty() => Some((s, self.bytes)),
            // Longer than one token, so not borrowed, but still one
            // slice.
            Cow::Owned(ref t) if t.is_empty() && self.ring.is_empty() => {
                let xml = self.rest;
                let bytes =
                    xml.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(xml);
                if bytes.contains(&b'\r') {
                    return None;
                }
                Some((scan::xml_utf8(bytes)?, xml.len() as u64))
            }
            _ => None,
        }
    }

    #[inline]
    fn compact_text(&mut self) {
        let Cow::Owned(text) = &mut self.text else { return };
        if self.cur > 0 && self.cur >= text.len() - self.cur {
            text.drain(..self.cur);
            self.cur = 0;
        }
    }

    fn emit(&mut self, ev: XEv, depth: u32, pos: Position) {
        self.pending = ev;
        self.meta =
            EventMeta { depth, position: pos, flags: ValueFlags::empty() };
    }

    fn finish_tag(&mut self, id: Ids, prefix: Span, empty: bool) {
        self.events += (1 + self.ns_decls.len() + self.resolved_attrs.len()
            - self.field) as u64;
        self.field = 0;
        self.pending = if empty {
            self.meta.depth -= 1;
            XEv::EE(id, prefix)
        } else {
            XEv::None
        };
    }

    #[inline]
    fn tag<'a>(&'a self, name: Name<'a>) -> StartTag<'a> {
        StartTag {
            name,
            declarations: &self.ns_decls,
            attrs: &self.resolved_attrs,
            tables: &self.tables,
            text: &self.text,
            scratch: &self.ev_buf,
        }
    }

    fn flush_chars(&mut self) {
        if !self.chars.is_empty() {
            let pos = self.chars_pos;
            self.chars_len = 0;
            self.chars_ready = true;
            self.emit(XEv::CH, self.stack.len() as u32, pos);
        }
    }

    fn add_chars(&mut self, s: &str) -> Result<()> {
        if self.chars.is_empty() {
            self.chars_pos = self.pos_now();
        }
        self.chars_len += s.chars().count() as u64;
        if self.chars_len > self.cfg.limits.get_max_value_chars() {
            return Err(limit("character data longer than max_value_chars"));
        }
        self.chars.push_str(s);
        Ok(())
    }

    /// [`add_chars`](Self::add_chars) for `from..to` of the text the
    /// parser reads now, without copying it first.
    fn add_input(&mut self, from: usize, to: usize) -> Result<()> {
        if self.chars.is_empty() {
            self.chars_pos = self.pos_now();
        }
        let s = match self.ents.last() {
            Some(e) => &e.text[e.pos + from..e.pos + to],
            None => &self.text[self.cur + from..self.cur + to],
        };
        self.chars_len += s.chars().count() as u64;
        if self.chars_len > self.cfg.limits.get_max_value_chars() {
            return Err(limit("character data longer than max_value_chars"));
        }
        self.chars.push_str(s);
        Ok(())
    }

    /// Enters an internal entity, checking recursion and the expansion
    /// limits.
    fn enter_entity(&mut self, name: &str, text: String) -> Result<()> {
        if self.ents.iter().any(|e| e.name == name) {
            return Err(xml_err("an entity that refers to itself"));
        }
        if self.ents.len() as u32 + 1 > self.cfg.limits.get_max_entity_depth()
        {
            return Err(limit("entities nested deeper than max_entity_depth"));
        }
        self.expanded += text.len() as u64;
        if self.expanded > self.cfg.limits.get_max_expanded_bytes() {
            return Err(limit("entity expansion beyond max_expanded_bytes"));
        }
        self.ents.push(Src {
            name: name.into(),
            text,
            pos: 0,
            depth: self.stack.len(),
        });
        Ok(())
    }

    // ----- The parser -----

    fn produce(&mut self) -> Result<bool> {
        loop {
            if let Some(e) = self.ents.last() {
                if e.pos >= e.text.len() {
                    if self.stack.len() != e.depth {
                        return Err(xml_err(
                            "an entity's replacement text is not balanced",
                        ));
                    }
                    self.ents.pop();
                    continue;
                }
            }
            let (s, fin) = self.peek();
            if s.is_empty() {
                if !fin {
                    if self.text.len() - self.cur > self.token_cap() {
                        return Err(limit(
                            "a token longer than the limits allow",
                        ));
                    }
                    return Ok(false);
                }
                if let Some(e) = self.decode_err.take() {
                    return Err(e.at(self.pos_now()));
                }
                return match self.phase {
                    XPhase::Prolog => Err(xml_err("no document element")),
                    XPhase::Content => Err(xml_err(
                        "the input ends inside the document element",
                    )),
                    XPhase::Epilog => {
                        let pos = self.pos_now();
                        self.emit(XEv::ED, 0, pos);
                        self.phase = XPhase::Done;
                        Ok(true)
                    }
                    XPhase::Done => Ok(true),
                };
            }
            let r = match self.phase {
                XPhase::Prolog | XPhase::Epilog => self.misc_step()?,
                XPhase::Content => self.content_step()?,
                XPhase::Done => return Ok(true),
            };
            match r {
                P::Again => continue,
                P::Produced => return Ok(true),
                P::Need => {
                    if self.text.len() - self.cur > self.token_cap() {
                        return Err(limit(
                            "a token longer than the limits allow",
                        ));
                    }
                    return Ok(false);
                }
            }
        }
    }

    fn token_cap(&self) -> usize {
        let l = &self.cfg.limits;
        (l.get_max_value_chars() as usize)
            .saturating_mul(4)
            .saturating_add(l.get_max_expanded_bytes() as usize)
            .saturating_add(1 << 16)
    }

    /// Finds `lit` after `from` in the current text; `Err(P::Need)`
    /// when it may still come.
    fn find(
        &mut self,
        lit: &str,
        from: usize,
    ) -> Result<core::result::Result<usize, P>> {
        let fin = self.peek().1;
        match self.search(lit, from) {
            Some(i) => Ok(Ok(i)),
            None if fin => Err(xml_err("markup that does not end")),
            None => Ok(Err(P::Need)),
        }
    }

    /// Finds the ASCII `lit` at or after `from`, resuming where an
    /// earlier search for this token stopped.
    fn search(&mut self, lit: &str, from: usize) -> Option<usize> {
        let (s, _) = self.peek();
        let mut start = from.max(self.searched.saturating_sub(lit.len() - 1));
        while !s.is_char_boundary(start) {
            start -= 1;
        }
        let found = s.get(start..)?.find(lit).map(|i| start + i);
        if found.is_none() {
            self.searched = s.len();
        }
        found
    }

    fn misc_step(&mut self) -> Result<P> {
        let (s, fin) = self.peek();
        let c = s.chars().next().expect("not empty");
        if is_space(c) {
            let n = s.len() - s.trim_start_matches(is_space).len();
            self.at_start = false;
            self.adv(n);
            return Ok(P::Again);
        }
        if c != '<' {
            return Err(xml_err(if self.phase == XPhase::Epilog {
                "text after the document element"
            } else {
                "text before the document element"
            })
            .at(self.pos_now()));
        }
        if s.len() < 9
            && !fin
            && ["<!DOCTYPE", "<!--", "<?"]
                .iter()
                .any(|m| m.starts_with(s) && s.len() < m.len())
        {
            return Ok(P::Need);
        }
        if s.starts_with("<?") {
            return self.pi();
        }
        if s.starts_with("<!--") {
            return self.comment();
        }
        if s.starts_with("<!DOCTYPE") {
            if self.phase != XPhase::Prolog || self.seen_doctype {
                return Err(xml_err(
                    "a DOCTYPE after the document element or a second one",
                )
                .at(self.pos_now()));
            }
            return self.doctype();
        }
        if s.starts_with("<!") || s.starts_with("</") {
            return Err(xml_err(
                "markup not allowed outside the document element",
            )
            .at(self.pos_now()));
        }
        if self.phase == XPhase::Epilog {
            return Err(
                xml_err("a second document element").at(self.pos_now())
            );
        }
        self.at_start = false;
        self.start_tag()
    }

    fn content_step(&mut self) -> Result<P> {
        // Markup ends a run of ]: a ]]> must be one piece of text.
        if self.peek().0.starts_with('<') {
            self.brackets = 0;
        }
        let (s, fin) = self.peek();
        let b0 = s.as_bytes()[0];
        if b0 == b'<' {
            const CDATA: &str = "<![CDATA[";
            if s.len() >= 2 && s.as_bytes()[1] == b'!' {
                if s.starts_with(CDATA) {
                    let end = match self.find("]]>", CDATA.len())? {
                        Ok(e) => e,
                        Err(p) => return Ok(p),
                    };
                    self.add_input(CDATA.len(), end)?;
                    self.brackets = 0;
                    self.adv(end + 3);
                    return Ok(P::Again);
                }
                if !fin && s.len() < CDATA.len() && CDATA.starts_with(s) {
                    return Ok(P::Need);
                }
                if !self.chars.is_empty() {
                    self.flush_chars();
                    return Ok(P::Produced);
                }
                if !fin && s.len() < 4 && "<!--".starts_with(s) {
                    return Ok(P::Need);
                }
                if s.starts_with("<!--") {
                    return self.comment();
                }
                return Err(xml_err("markup not allowed in content")
                    .at(self.pos_now()));
            }
            if !fin && s.len() == 1 {
                return Ok(P::Need);
            }
            if !self.chars.is_empty() {
                self.flush_chars();
                return Ok(P::Produced);
            }
            if s.len() >= 2 {
                let b1 = s.as_bytes()[1];
                if b1 == b'/' {
                    return self.end_tag();
                }
                if b1 == b'?' {
                    return self.pi();
                }
            }
            return self.start_tag();
        }
        if b0 == b'&' {
            return self.reference();
        }
        // A run of text up to markup or a reference.
        let bytes = s.as_bytes();
        let mut brackets = self.brackets;
        let mut n = 0;
        loop {
            let run = scan::find_any(&bytes[n..], *b"<&]");
            if run > 0 {
                if brackets >= 2 && bytes[n] == b'>' {
                    return Err(
                        xml_err("]]> in character data").at(self.pos_now())
                    );
                }
                brackets = 0;
                n += run;
            }
            if bytes.get(n) != Some(&b']') {
                break;
            }
            while bytes.get(n) == Some(&b']') {
                brackets = brackets.saturating_add(1);
                n += 1;
            }
        }

        // Zero-copy fast path: single text run directly followed by a non-CDATA
        // tag (`<tag`, `</tag`, `<?pi`), outside entities and with `chars` empty.
        let flush_now = n < bytes.len()
            && bytes[n] == b'<'
            && ((n + 1 < bytes.len() && bytes[n + 1] != b'!')
                || (fin && !s[n..].starts_with("<![CDATA[")));
        if flush_now && self.chars.is_empty() && self.ents.is_empty() {
            let max = self.cfg.limits.get_max_value_chars();
            if n as u64 > max && s[..n].chars().count() as u64 > max {
                return Err(limit(
                    "character data longer than max_value_chars",
                ));
            }
            let pos = self.pos_now();
            let span = (self.cur, self.cur + n);
            self.brackets = 0;
            self.adv(n);
            self.emit(XEv::Text(span), self.stack.len() as u32, pos);
            return Ok(P::Produced);
        }
        self.brackets = brackets;
        self.add_input(0, n)?;
        self.adv(n);
        if flush_now {
            self.brackets = 0;
            self.flush_chars();
            return Ok(P::Produced);
        }
        Ok(P::Again)
    }

    fn reference(&mut self) -> Result<P> {
        let pos = self.pos_now();
        let (s, _) = self.peek();
        let Some(end) = s.find(';') else {
            let (_, fin) = self.peek();
            if fin
                || s.len() > 1024
                || s[1..].contains(|c: char| !is_name_char(c) && c != '#')
            {
                return Err(xml_err("an unterminated reference").at(pos));
            }
            return Ok(P::Need);
        };
        let body = &s[1..end];
        if let Some(c) = reference_char(body).map_err(|e| e.at(pos))? {
            self.brackets = 0;
            let mut b = [0u8; 4];
            self.add_chars(c.encode_utf8(&mut b))?;
            self.adv(end + 1);
            return Ok(P::Again);
        }
        let body = String::from(body);
        self.brackets = 0;
        if !is_name(&body) {
            return Err(xml_err("a reference that is not a name").at(pos));
        }
        match self.dtd.entity(&body).cloned() {
            Some(Entity::Internal(text)) => {
                self.adv(end + 1);
                self.enter_entity(&body, text).map_err(|e| e.at(pos))?;
                Ok(P::Again)
            }
            Some(Entity::Unparsed) => {
                Err(xml_err("a reference to an unparsed entity").at(pos))
            }
            Some(Entity::External) => self.entity_ref_event(&body, end, pos),
            None if self.dtd.has_external || self.dtd.unread_pe => {
                self.entity_ref_event(&body, end, pos)
            }
            None => Err(xml_err("an undeclared entity").at(pos)),
        }
    }

    fn entity_ref_event(
        &mut self,
        name: &str,
        end: usize,
        pos: Position,
    ) -> Result<P> {
        if !self.chars.is_empty() {
            self.flush_chars();
            return Ok(P::Produced);
        }
        self.adv(end + 1);
        let span = self.push_ev_str(name);
        self.emit(XEv::ER(span), self.stack.len() as u32, pos);
        Ok(P::Produced)
    }

    fn comment(&mut self) -> Result<P> {
        let pos = self.pos_now();
        let fin = self.peek().1;
        let i = match self.search("--", 4) {
            Some(i) => i,
            None if fin => {
                return Err(xml_err("a comment that does not end").at(pos));
            }
            None => return Ok(P::Need),
        };
        let (s, fin) = self.peek();
        match s.as_bytes().get(i + 2) {
            Some(b'>') => {}
            Some(_) => return Err(xml_err("-- inside a comment").at(pos)),
            None if fin => {
                return Err(xml_err("a comment that does not end").at(pos));
            }
            None => return Ok(P::Need),
        }
        let span = if self.cfg.report_comments {
            let start = self.ev_buf.len();
            match self.ents.last() {
                Some(e) => self.ev_buf.push_str(&e.text[e.pos + 4..e.pos + i]),
                None => self
                    .ev_buf
                    .push_str(&self.text[self.cur + 4..self.cur + i]),
            }
            Some((start, self.ev_buf.len()))
        } else {
            None
        };
        self.at_start = false;
        self.adv(i + 3);
        if let Some(span) = span {
            self.emit(XEv::CM(span), self.stack.len() as u32, pos);
            return Ok(P::Produced);
        }
        Ok(P::Again)
    }

    fn pi(&mut self) -> Result<P> {
        let pos = self.pos_now();
        let end = match self.find("?>", 2)? {
            Ok(e) => e,
            Err(p) => return Ok(p),
        };
        let (s, _) = self.peek();
        let body: String = s[2..end].into();
        let tn = body.find(is_space).unwrap_or(body.len());
        let target = &body[..tn];
        let data = body[tn..].trim_start_matches(is_space);
        if tn < body.len() && tn == 0
            || !is_name(target)
            || target.contains(':')
        {
            return Err(xml_err("a PI target that is not a name").at(pos));
        }
        if target.eq_ignore_ascii_case("xml") {
            if target == "xml" && self.at_start && self.phase == XPhase::Prolog
            {
                self.standalone = xml_decl(
                    data,
                    matches!(self.enc, Enc::Utf16Le | Enc::Utf16Be),
                )
                .map_err(|e| e.at(pos))?;
                self.at_start = false;
                self.adv(end + 2);
                return Ok(P::Again);
            }
            return Err(xml_err("a PI with the target xml").at(pos));
        }
        let spans = if self.cfg.report_pis {
            let ts = self.push_ev_str(target);
            let ds = self.push_ev_str(data);
            Some((ts, ds))
        } else {
            None
        };
        self.at_start = false;
        self.adv(end + 2);
        if let Some((ts, ds)) = spans {
            self.emit(XEv::PI(ts, ds), self.stack.len() as u32, pos);
            return Ok(P::Produced);
        }
        Ok(P::Again)
    }

    /// The end of a tag: the `>` outside quoted values.
    fn tag_end(&mut self) -> Result<core::result::Result<usize, P>> {
        let (mut i, mut quote) = self.partial_tag.take().unwrap_or((1, 0));
        let (s, fin) = self.peek();
        let bytes = s.as_bytes();
        while i < bytes.len() {
            i += if quote == 0 {
                scan::find_any(&bytes[i..], *b"<>\"'")
            } else {
                scan::find_any(&bytes[i..], [quote])
            };
            let Some(&b) = bytes.get(i) else { break };
            if quote != 0 {
                quote = 0;
            } else {
                match b {
                    b'>' => return Ok(Ok(i)),
                    b'<' => return Err(xml_err("< inside a tag")),
                    _ => quote = b,
                }
            }
            i += 1;
        }
        if fin {
            Err(xml_err("a tag that does not end"))
        } else {
            self.partial_tag = Some((i, quote));
            Ok(Err(P::Need))
        }
    }

    fn start_tag(&mut self) -> Result<P> {
        let pos = self.pos_now();
        // A split tag resumes the delimiter scan until all its bytes arrive.
        if self.partial_tag.is_some() {
            if let Err(p) = self.tag_end().map_err(|e| e.at(pos))? {
                return Ok(p);
            }
        }
        let (input, start) = match self.ents.last() {
            Some(e) => (e.text.as_str(), e.pos),
            None => (self.text.as_ref(), self.cur),
        };
        let mut cursor = Cur { s: input, i: start + 1 };
        self.raw_attrs.clear();
        let (mut qname, empty) = match cursor.start_tag(&mut self.raw_attrs) {
            Ok(tag) => tag,
            Err(error) => {
                return match self.tag_end().map_err(|e| e.at(pos))? {
                    Ok(_) => Err(error.at(pos)),
                    Err(p) => Ok(p),
                };
            }
        };
        let len = cursor.i - start;
        let limits = self.cfg.limits;
        if self.stack.len() as u32 + 1 > limits.get_max_depth() {
            return Err(limit("elements nested deeper than max_depth").at(pos));
        }

        // Only tags with DTD defaults need space for additional names and values.
        let defs = self.dtd.attdefs(&input[qname.0..qname.1]);
        let tag = if defs.is_empty() {
            input
        } else {
            self.tag_buf.clear();
            self.tag_buf.push_str(&input[start..cursor.i]);
            qname = (qname.0 - start, qname.1 - start);
            for AttrSpan { name: n, value: v, .. } in &mut self.raw_attrs {
                *n = (n.0 - start, n.1 - start);
                *v = (v.0 - start, v.1 - start);
            }
            for d in defs {
                let Some(value) = &d.default else { continue };
                if self
                    .raw_attrs
                    .iter()
                    .any(|a| self.tag_buf[a.name.0..a.name.1] == d.name)
                {
                    continue;
                }
                let a = self.tag_buf.len();
                self.tag_buf.push_str(&d.name);
                let b = self.tag_buf.len();
                self.tag_buf.push_str(value);
                self.raw_attrs.push(AttrSpan {
                    name: (a, b),
                    value: (b, self.tag_buf.len()),
                    clean: false,
                    declaration: d.name == "xmlns" || d.name.starts_with("xmlns:"),
                });
            }
            self.tag_buf.as_str()
        };

        let max = limits.get_max_value_chars();
        let ns_mark = self.ns.len();
        self.ns_decls.clear();
        let mut value = |attr: &AttrSpan, buf: &mut String| {
            let AttrSpan { name: ns, value: vs, clean, .. } = *attr;
            let name_str = &tag[ns.0..ns.1];
            let raw = &tag[vs.0..vs.1];
            let (val_span, value) =
                if clean && defs.is_empty() && self.ents.is_empty() {
                    (ValSpan::Text(vs.0, vs.1), raw)
                } else {
                    let a = buf.len();
                    normalize_into(
                        &self.dtd,
                        &limits,
                        &mut self.expanded,
                        raw,
                        buf,
                        &mut self.norm_open,
                    )
                    .map_err(|e| e.at(pos))?;
                    if defs.iter().any(|d| !d.cdata && d.name == name_str) {
                        let collapsed = buf[a..]
                            .split(' ')
                            .filter(|x| !x.is_empty())
                            .collect::<Vec<_>>()
                            .join(" ");
                        buf.truncate(a);
                        buf.push_str(&collapsed);
                    }
                    (ValSpan::Ev(a, buf.len()), &buf[a..])
                };
            if value.len() as u64 > max && value.chars().count() as u64 > max {
                return Err(limit(
                    "an attribute value longer than max_value_chars",
                )
                .at(pos));
            }
            Ok(val_span)
        };
        // Declarations bind earlier attributes on the same tag.
        for attr in self.raw_attrs.iter().filter(|a| a.declaration) {
            let p = attr.declared_prefix(tag).map_err(|e| e.at(pos))?;
            if p == "xmlns" {
                return Err(
                    xml_err("the xmlns prefix cannot be declared").at(pos)
                );
            }
            let u_span = match value(attr, &mut self.ev_buf)? {
                ValSpan::Ev(a, b) => (a, b),
                ValSpan::Text(a, b) => {
                    let s = self.ev_buf.len();
                    self.ev_buf.push_str(&self.text[a..b]);
                    (s, self.ev_buf.len())
                }
            };
            let v = &self.ev_buf[u_span.0..u_span.1];
            if v == XMLNS_NS {
                return Err(
                    xml_err("the xmlns namespace cannot be bound").at(pos)
                );
            }
            if (p == "xml") != (v == XML_NS) {
                return Err(xml_err(
                    "the xml prefix and its namespace go only with each other",
                )
                .at(pos));
            }
            if !p.is_empty() && v.is_empty() {
                return Err(xml_err(
                    "a prefix cannot be bound to the empty URI",
                )
                .at(pos));
            }
            let p_span = if p.is_empty() {
                (0, 0)
            } else {
                let ps = self.ev_buf.len();
                self.ev_buf.push_str(p);
                (ps, self.ev_buf.len())
            };
            self.ns_decls.push((p_span, u_span));
        }
        let count = self.raw_attrs.len() - self.ns_decls.len();
        if count as u32 > limits.get_max_attributes() {
            return Err(limit("more attributes than max_attributes").at(pos));
        }
        for &(ps, us) in &self.ns_decls {
            let p = &self.ev_buf[ps.0..ps.1];
            let u = &self.ev_buf[us.0..us.1];
            self.ns.push((p.into(), u.into()));
        }

        let (eprefix_str, elocal_str) =
            split_qname(&tag[qname.0..qname.1]).map_err(|e| e.at(pos))?;
        let eprefix_span = if eprefix_str.is_empty() {
            (0, 0)
        } else {
            let s = self.ev_buf.len();
            self.ev_buf.push_str(eprefix_str);
            (s, self.ev_buf.len())
        };
        let uri = lookup_ns(&self.ns, eprefix_str)
            .ok_or_else(|| xml_err("an undeclared prefix").at(pos))?;
        let u = lookup_uri_id(&mut self.tables, &mut self.last_uri, uri)
            .map_err(|e| e.at(pos))?;
        let id = lookup_name_id(
            &mut self.tables,
            &mut self.name_cache,
            None,
            u,
            elocal_str,
        )
        .map_err(|e| e.at(pos))?;

        self.resolved_attrs.clear();
        // A clear bit proves this ID is new. Verify hits across URI
        // partitions and local IDs that share a bit.
        let mut seen = 0u64;
        for attr in self.raw_attrs.iter().filter(|a| !a.declaration) {
            let ns = attr.name;
            let vs = value(attr, &mut self.ev_buf)?;
            let (p, l) =
                split_qname(&tag[ns.0..ns.1]).map_err(|e| e.at(pos))?;
            let (p_span, au) = if p.is_empty() {
                ((0, 0), 0)
            } else {
                let ps = self.ev_buf.len();
                self.ev_buf.push_str(p);
                let p_span = (ps, self.ev_buf.len());
                let uri = lookup_ns(&self.ns, p)
                    .ok_or_else(|| xml_err("an undeclared prefix").at(pos))?;
                let au =
                    lookup_uri_id(&mut self.tables, &mut self.last_uri, uri)
                        .map_err(|e| e.at(pos))?;
                (p_span, au)
            };
            let aid = lookup_name_id(
                &mut self.tables,
                &mut self.name_cache,
                Some(id.0),
                au,
                l,
            )
            .map_err(|e| e.at(pos))?;
            let bit = 1u64 << (aid.0.local & 63);
            if seen & bit != 0
                && self
                    .resolved_attrs
                    .iter()
                    .any(|&(other, _, _)| other == aid)
            {
                return Err(xml_err(
                    "two attributes with the same expanded name",
                )
                .at(pos));
            }
            seen |= bit;
            self.resolved_attrs.push((aid, p_span, vs));
        }

        self.adv(len);
        let depth = self.stack.len() as u32 + 1;
        self.emit(XEv::SE(id, eprefix_span, empty), depth, pos);
        if empty {
            self.ns.truncate(ns_mark);
        } else {
            let ep = &self.ev_buf[eprefix_span.0..eprefix_span.1];
            let prefix = (!ep.is_empty()).then(|| ep.into());
            self.stack.push(Open { id, prefix, ns_mark });
        }
        self.phase = if self.stack.is_empty() {
            XPhase::Epilog
        } else {
            XPhase::Content
        };
        Ok(P::Produced)
    }

    fn end_tag(&mut self) -> Result<P> {
        let pos = self.pos_now();
        if self.partial_tag.is_some() {
            if let Err(p) = self.tag_end().map_err(|e| e.at(pos))? {
                return Ok(p);
            }
        }
        let open = self.stack.last().ok_or_else(|| {
            xml_err("an end tag with no element open").at(pos)
        })?;
        let local = self.tables.global_ref().locals().resolve(open.id.1.local);
        let (s, _) = self.peek();
        let spelling = &s[2..];
        let tail = match &open.prefix {
            None => Some(spelling),
            Some(p) => spelling
                .strip_prefix(p.as_ref())
                .and_then(|s| s.strip_prefix(':')),
        };
        let end = tail.and_then(|s| s.strip_prefix(local)).and_then(|tail| {
            let tail = tail.trim_start_matches(is_space);
            tail.starts_with('>').then(|| s.len() - tail.len())
        });
        let end = match end {
            Some(end) => {
                self.partial_tag = None;
                end
            }
            None => match self.tag_end().map_err(|e| e.at(pos))? {
                Ok(_) => {
                    return Err(xml_err(
                        "an end tag that does not match the start tag",
                    )
                    .at(pos));
                }
                Err(p) => return Ok(p),
            },
        };
        if let Some(e) = self.ents.last() {
            if self.stack.len() <= e.depth {
                return Err(xml_err(
                    "an entity's replacement text is not balanced",
                )
                .at(pos));
            }
        }
        self.adv(end + 1);
        let open = self.stack.pop().expect("checked above");
        self.ns.truncate(open.ns_mark);
        let p_span = match &open.prefix {
            Some(p) => self.push_ev_str(p),
            None => (0, 0),
        };
        self.emit(XEv::EE(open.id, p_span), self.stack.len() as u32, pos);
        if self.stack.is_empty() {
            self.phase = XPhase::Epilog;
        }
        Ok(P::Produced)
    }

    // ----- The DOCTYPE -----

    fn doctype(&mut self) -> Result<P> {
        let pos = self.pos_now();
        let (s, fin) = self.peek();
        // Find the closing '>' past quotes, the internal subset, and
        // comments and PIs in it.
        // A scan that stopped for input resumes where it stopped, and
        // a quote, comment or PI it was in resumes its search too.
        let b = s.as_bytes();
        let (stop, in_subset) = self.doctype_at;
        let mut i = stop;
        let mut subset = in_subset;
        let mut end = None;
        // The last point the scan saw four bytes ahead of: resuming
        // there decides `<!--` and `<?` as a scan of the whole would.
        let mut safe = (stop, subset);
        let seen = self.searched;
        let resume = |i: usize, skip: usize, lit: &str| {
            let mut from = i + skip;
            if i == stop {
                from = from.max(seen.saturating_sub(lit.len() - 1));
                while !s.is_char_boundary(from) {
                    from -= 1;
                }
            }
            s[from..].find(lit).map(|j| from + j + lit.len())
        };
        while i < b.len() {
            if i + 4 <= b.len() {
                safe = (i, subset);
            }
            match b[i] {
                q @ (b'"' | b'\'') => {
                    let q = if q == b'"' { "\"" } else { "'" };
                    match resume(i, 1, q) {
                        Some(j) => i = j,
                        None => break,
                    }
                }
                b'<' if subset && s[i..].starts_with("<!--") => {
                    match resume(i, 0, "-->") {
                        Some(j) => i = j,
                        None => break,
                    }
                }
                b'<' if subset && s[i..].starts_with("<?") => {
                    match resume(i, 0, "?>") {
                        Some(j) => i = j,
                        None => break,
                    }
                }
                b'[' if !subset => {
                    subset = true;
                    i += 1;
                }
                b']' if subset => {
                    subset = false;
                    i += 1;
                }
                b'>' if !subset => {
                    end = Some(i);
                    break;
                }
                _ => i += 1,
            }
        }
        let Some(end) = end else {
            if fin {
                return Err(xml_err("a DOCTYPE that does not end").at(pos));
            }
            // Stopped in a quote, comment or PI: that search resumes.
            let len = s.len();
            if i < len {
                self.doctype_at = (i, subset);
                self.searched = len;
            } else {
                self.doctype_at = safe;
                self.searched = 0;
            }
            return Ok(P::Need);
        };
        let token: String = s[9..end].into();
        self.adv(end + 1);
        self.seen_doctype = true;
        self.at_start = false;
        let mut c = Cur { s: &token, i: 0 };
        let bad = || xml_err("a malformed DOCTYPE").at(pos);
        if !c.ws() {
            return Err(bad());
        }
        let name = c.name().ok_or_else(bad)?.to_string();
        c.ws();
        let (mut public, mut system) = (String::new(), String::new());
        if c.eat("SYSTEM") {
            c.ws();
            system = c.quoted().ok_or_else(bad)?.into();
            self.dtd.has_external = true;
        } else if c.eat("PUBLIC") {
            c.ws();
            public = c.quoted().ok_or_else(bad)?.into();
            c.ws();
            system = c.quoted().ok_or_else(bad)?.into();
            self.dtd.has_external = true;
        }
        c.ws();
        let mut text = String::new();
        if c.eat("[") {
            let r = c.rest();
            let close = r.rfind(']').ok_or_else(bad)?;
            text = r[..close].into();
            c.i += close + 1;
            c.ws();
        }
        if !c.done() {
            return Err(bad());
        }
        self.subset(&text, 0).map_err(|e| {
            if e.position() == Position::default() { e.at(pos) } else { e }
        })?;
        if self.cfg.report_doctype {
            let ns = self.push_ev_str(&name);
            let ps = self.push_ev_str(&public);
            let ss = self.push_ev_str(&system);
            let ts = self.push_ev_str(&text);
            self.emit(XEv::DT(ns, ps, ss, ts), 0, pos);
            return Ok(P::Produced);
        }
        Ok(P::Again)
    }

    fn subset(&mut self, text: &str, depth: u32) -> Result<()> {
        let mut c = Cur { s: text, i: 0 };
        let bad = || xml_err("a malformed declaration in the internal subset");
        loop {
            c.ws();
            if c.done() {
                return Ok(());
            }
            if c.eat("%") {
                let name = c.name().ok_or_else(bad)?.to_string();
                if !c.eat(";") {
                    return Err(bad());
                }
                match self
                    .dtd
                    .pes
                    .iter()
                    .find(|(n, _)| *n == name)
                    .map(|(_, e)| e.clone())
                {
                    Some(Entity::Internal(t)) => {
                        if depth + 1 > self.cfg.limits.get_max_entity_depth() {
                            return Err(limit(
                                "entities nested deeper than max_entity_depth",
                            ));
                        }
                        self.expanded += t.len() as u64;
                        if self.expanded
                            > self.cfg.limits.get_max_expanded_bytes()
                        {
                            return Err(limit(
                                "entity expansion beyond max_expanded_bytes",
                            ));
                        }
                        self.subset(&t, depth + 1)?;
                    }
                    _ => self.dtd.unread_pe = true,
                }
            } else if c.eat("<!--") {
                let text = c.until("-->").ok_or_else(bad)?;
                if text.contains("--") || text.ends_with('-') {
                    return Err(xml_err("-- inside a comment"));
                }
            } else if c.eat("<?") {
                c.until("?>").ok_or_else(bad)?;
            } else if c.eat("<!ENTITY") {
                if self.cfg.entities == EntityPolicy::PredefinedOnly {
                    return Err(xml_err(
                        "an entity declaration under EntityPolicy::PredefinedOnly",
                    ));
                }
                if !c.ws() {
                    return Err(bad());
                }
                let pe = c.eat("%");
                if pe && !c.ws() {
                    return Err(bad());
                }
                let name = c.name().ok_or_else(bad)?.to_string();
                c.ws();
                let ent = if let Some(v) = c.quoted() {
                    Entity::Internal(expand_char_refs(v)?)
                } else {
                    if c.eat("SYSTEM") {
                        c.ws();
                        c.quoted().ok_or_else(bad)?;
                    } else if c.eat("PUBLIC") {
                        c.ws();
                        c.quoted().ok_or_else(bad)?;
                        c.ws();
                        c.quoted().ok_or_else(bad)?;
                    } else {
                        return Err(bad());
                    }
                    c.ws();
                    if c.eat("NDATA") {
                        c.ws();
                        c.name().ok_or_else(bad)?;
                        Entity::Unparsed
                    } else {
                        Entity::External
                    }
                };
                c.ws();
                if !c.eat(">") {
                    return Err(bad());
                }
                let ignore = self.dtd.unread_pe && !self.standalone;
                if !ignore {
                    let list = if pe {
                        &mut self.dtd.pes
                    } else {
                        &mut self.dtd.entities
                    };
                    if !list.iter().any(|(n, _)| *n == name) {
                        list.push((name, ent));
                    }
                }
            } else if c.eat("<!ATTLIST") {
                if !c.ws() {
                    return Err(bad());
                }
                let element = c.name().ok_or_else(bad)?.to_string();
                let mut defs = Vec::new();
                loop {
                    c.ws();
                    if c.eat(">") {
                        break;
                    }
                    let name = c.name().ok_or_else(bad)?.to_string();
                    c.ws();
                    let cdata = c.eat("CDATA");
                    if !cdata {
                        if c.eat("NOTATION") {
                            c.ws();
                        }
                        if c.eat("(") {
                            c.until(")").ok_or_else(bad)?;
                        } else {
                            c.name().ok_or_else(bad)?;
                        }
                    }
                    c.ws();
                    let default = if c.eat("#REQUIRED") || c.eat("#IMPLIED") {
                        None
                    } else {
                        if c.eat("#FIXED") {
                            c.ws();
                        }
                        Some(c.quoted().ok_or_else(bad)?.to_string())
                    };
                    defs.push(AttDef { name, cdata, default });
                }
                let ignore = self.dtd.unread_pe && !self.standalone;
                if !ignore {
                    match self
                        .dtd
                        .attlists
                        .iter_mut()
                        .find(|(n, _)| *n == element)
                    {
                        Some((_, list)) => {
                            for d in defs {
                                if !list.iter().any(|x| x.name == d.name) {
                                    list.push(d);
                                }
                            }
                        }
                        None => self.dtd.attlists.push((element, defs)),
                    }
                }
            } else if c.eat("<!ELEMENT") || c.eat("<!NOTATION") {
                c.skip_decl().ok_or_else(bad)?;
            } else {
                return Err(bad());
            }
        }
    }

    #[inline]
    fn prepare(&mut self) -> Result<Option<crate::Status>> {
        if self.poisoned {
            return Err(Error::new(
                ErrorKind::State,
                "the reader is poisoned by an earlier error",
            ));
        }
        if !matches!(self.pending, XEv::None) {
            return Ok(None);
        }
        if self.chars_ready {
            self.chars.clear();
            self.chars_ready = false;
        }
        self.ev_buf.clear();
        if self.phase == XPhase::Done {
            return Ok(Some(crate::Status::End));
        }
        if !self.started {
            self.started = true;
            self.emit(XEv::SD, 0, self.pos_now());
            return Ok(None);
        }
        loop {
            if !self.ring.is_empty() || self.pending_cr {
                self.compact_text();
                self.decode_input();
            }
            return match self.produce() {
                Ok(true) => Ok(None),
                Ok(false) if !self.rest.is_empty() => {
                    // A `from_slice` document feeds itself.
                    let n = self.ring.feed(self.rest);
                    self.rest = &self.rest[n..];
                    self.ended = self.rest.is_empty();
                    continue;
                }
                Ok(false) => Ok(Some(crate::Status::NeedInput)),
                Err(e) => {
                    self.poisoned = true;
                    Err(if e.position() == Position::default() {
                        e.at(self.pos_now())
                    } else {
                        e
                    })
                }
            };
        }
    }

    fn step(&mut self) -> Result<Step<'_>> {
        if let Some(status) = self.prepare()? {
            return Ok(match status {
                crate::Status::End => Step::End,
                crate::Status::NeedInput => Step::NeedInput,
            });
        }
        let meta = self.meta;
        Ok(Step::Event(self.take_event(), meta))
    }

    #[inline(always)]
    fn take_event(&mut self) -> Event<'_> {
        if let XEv::SE(id, prefix, empty) = self.pending {
            let i = self.field;
            let declarations = self.ns_decls.len();
            if i == declarations + self.resolved_attrs.len() {
                self.finish_tag(id, prefix, empty);
            } else {
                self.events += 1;
                self.field += 1;
            }
            if i > declarations {
                let (aid, p, v) = self.resolved_attrs[i - declarations - 1];
                let name = xname(&self.tables, aid, &self.ev_buf[p.0..p.1]);
                let value = match v {
                    ValSpan::Text(a, b) => &self.text[a..b],
                    ValSpan::Ev(a, b) => &self.ev_buf[a..b],
                };
                return Event::Attribute(name, Value::Str(value));
            }
            let name =
                xname(&self.tables, id, &self.ev_buf[prefix.0..prefix.1]);
            return if i == 0 {
                Event::StartElement(name)
            } else {
                Event::Namespace(
                    self.tag(name).namespace(self.ns_decls[i - 1]),
                )
            };
        }
        self.events += 1;
        let text = |s: Span| &self.ev_buf[s.0..s.1];
        let result = match self.pending {
            XEv::SD => Event::StartDocument,
            XEv::ED => Event::EndDocument,
            XEv::EE(id, p) => {
                Event::EndElement(xname(&self.tables, id, text(p)))
            }
            XEv::CH => Event::Characters(Value::Str(&self.chars)),
            XEv::Text((a, b)) => {
                Event::Characters(Value::Str(&self.text[a..b]))
            }
            XEv::CM(s) => Event::Comment(text(s)),
            XEv::PI(t, d) => {
                Event::ProcessingInstruction { target: text(t), data: text(d) }
            }
            XEv::DT(n, p, s, t) => Event::Doctype(Doctype {
                name: text(n),
                public_id: text(p),
                system_id: text(s),
                text: text(t),
            }),
            XEv::ER(n) => Event::EntityReference(text(n)),
            XEv::SE(..) | XEv::None => unreachable!(),
        };
        self.pending = XEv::None;
        result
    }
}

fn xname<'a>(
    t: &'a SessionTables<'_>,
    (_, global): Ids,
    prefix: &'a str,
) -> Name<'a> {
    let pool = t.global_ref();
    let n = Name::new(
        pool.uris().resolve(global.uri),
        pool.locals().resolve(global.local),
    );
    let n = if prefix.is_empty() { n } else { n.with_prefix(prefix) };
    n.with_ids(None, Some(global)).with_pool(pool)
}
