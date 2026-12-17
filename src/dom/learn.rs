// src/dom/learn.rs
//
// Schemas learned from example documents
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! [`Learner`] reads example documents and learns a schema that accepts
//! them. [`Learner::schemas`] writes it as XML Schema documents, one
//! per namespace, as text any XSD tool can read. [`Learner::grammars`]
//! builds the EXI grammars for it directly, the same grammars this
//! crate's XSD compiler makes from those documents, so a learned schema
//! is used exactly like one written by hand: for strict schema-informed
//! streams, or saved as an `.exig`.
//!
//! ```
//! use exi::dom::learn::Learner;
//! let mut learn = Learner::new();
//! learn.xml(br#"<order id="17"><item sku="A-1" qty="2"/><item sku="B-7" qty="1"/><note>rush</note></order>"#)?;
//! learn.xml(br#"<order id="18"><item sku="C-3" qty="5"/></order>"#)?;
//! let xsd = learn.schemas();
//! assert_eq!(xsd.len(), 1);                               // no namespaces: one document
//! assert_eq!(xsd[0].text, r#"<?xml version="1.0" encoding="UTF-8"?>
//! <xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" elementFormDefault="qualified">
//!   <xs:element name="item">
//!     <xs:complexType>
//!       <xs:attribute name="qty" type="xs:unsignedInt" use="required"/>
//!       <xs:attribute name="sku" type="xs:string" use="required"/>
//!     </xs:complexType>
//!   </xs:element>
//!   <xs:element name="note" type="xs:string"/>
//!   <xs:element name="order">
//!     <xs:complexType>
//!       <xs:sequence>
//!         <xs:element ref="item" maxOccurs="unbounded"/>
//!         <xs:element ref="note" minOccurs="0"/>
//!       </xs:sequence>
//!       <xs:attribute name="id" type="xs:unsignedInt" use="required"/>
//!     </xs:complexType>
//!   </xs:element>
//! </xs:schema>
//! "#);
//! let grammars = learn.grammars()?;                       // ready for strict streams
//! assert!(grammars.name_id("", "sku").is_some());
//! # Ok::<(), exi::Error>(())
//! ```
//!
//! # What is learned
//!
//! Every element name becomes a global element declaration, so an
//! element means the same wherever it appears, and recursion needs
//! nothing special.
//!
//! | Seen in the examples | Declared |
//! |---|---|
//! | Children always in one order, each name in one run | `xs:sequence` of references in that order |
//! | Children in varying order, or a name in two runs | `xs:choice minOccurs="0" maxOccurs="unbounded"` |
//! | A child missing from some instances | `minOccurs="0"` |
//! | A child repeated in a run | `maxOccurs="unbounded"` |
//! | Text and children in one element | `mixed="true"` |
//! | Text only | a simple type, or simple content with the attributes |
//! | Neither | empty content |
//! | An attribute on every instance | `use="required"` |
//! | An attribute in a namespace (`xlink:href`, `xml:lang`) | a global attribute in that namespace's document |
//!
//! The order of the examples does not change the schema: a choice lists
//! its members by name, and so does a sequence where the examples leave
//! the order open. Learners given the same documents in any order make
//! grammars that read each other's streams (EXI codes a choice's
//! elements in schema order).
//!
//! Indentation between elements is not text: it is whitespace only.
//! `xsi:nil="true"` marks the element `nillable="true"` without
//! widening its type to `string`; comments, PIs and other `xsi:`
//! attributes are not learned (strict streams cannot carry comments or
//! PIs, and `xsi:` attributes are not declared in schemas).
//!
//! Values get the narrowest type all of them fit, tried in this order:
//! `boolean` (`true`/`false`), an integer type, `decimal`, `double`,
//! `dateTime`, `date`, `time`, then `string`. An element that is empty
//! in some instances has the value `""`, which only `string` fits.
//!
//! # Fit
//!
//! [`Fit::General`] (the default) declares built-in types only, so
//! other documents like the examples are likely to fit too.
//! [`Fit::Exact`] also declares what the examples show and
//! nothing more, for the smallest streams of exactly these documents:
//! integer ranges as facets (EXI codes a range of 4096 values or fewer
//! in n bits), and strings that repeat a few values as enumerations.
//!
//! ```
//! use exi::dom::learn::{Fit, Learner};
//! let doc = br#"<log><e level="info" code="200"/><e level="warn" code="404"/><e level="info" code="200"/><e level="info" code="301"/></log>"#;
//! let mut learn = Learner::new().fit(Fit::Exact);
//! learn.xml(doc)?;
//! let text = &learn.schemas()[0].text;
//! assert!(text.contains(r#"<xs:minInclusive value="200"/>"#));
//! assert!(text.contains(r#"<xs:enumeration value="info"/>"#));
//!
//! let mut general = Learner::new();
//! general.xml(doc)?;
//! assert!(general.schemas()[0].text.contains(r#"<xs:attribute name="level" type="xs:string" use="required"/>"#));
//! # Ok::<(), exi::Error>(())
//! ```
//!
//! # Namespaces
//!
//! Each namespace gets its own document; references across them use
//! `xs:import`. The first document is for the namespace of the first
//! document element. Prefixes are the ones the examples used, where
//! they are free.
//!
//! ```
//! use exi::dom::learn::Learner;
//! let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10">
//!   <use xlink:href="#a" x="1.5"/>
//! </svg>"##;
//! let mut learn = Learner::new();
//! learn.xml(svg)?;
//! let docs = learn.schemas();
//! assert_eq!(docs.iter().map(|d| (d.namespace.as_str(), d.location.as_str())).collect::<Vec<_>>(),
//!            [("http://www.w3.org/2000/svg", "schema.xsd"), ("http://www.w3.org/1999/xlink", "schema-xlink.xsd")]);
//! assert!(docs[0].text.contains(r#"<xs:import namespace="http://www.w3.org/1999/xlink" schemaLocation="schema-xlink.xsd"/>"#));
//! assert!(docs[0].text.contains(r#"<xs:attribute ref="xlink:href" use="required"/>"#));
//! assert!(docs[1].text.contains(r#"<xs:attribute name="href" type="xs:string"/>"#));
//! learn.grammars()?;
//! # Ok::<(), exi::Error>(())
//! ```
//!
//! # One plan, two outputs
//!
//! The learner keeps counts and up to [`Learner::max_enumeration`]
//! distinct values per slot, never whole documents. From those it plans
//! the declarations of each schema document once; the XSD text and the
//! grammars are both written from that plan, with the same built-in
//! types and content model construction as the XSD compiler
//! (EXI §8.5.4), so they cannot disagree.

use alloc::borrow::Cow;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write;

use super::{Document, NodeId, NodeKind};
use crate::grammar::GrammarSet;
use crate::grammar::components::{
    AttrUse, Builtins, Content, MAX_STATES, Particle, Parts, Prim, Term,
    assemble, rep_for, simple_states,
};
use crate::grammar::informed::{
    ElementId, Representation, SimpleTypeId, TypeId,
};
use crate::lexical;
use crate::strings::{GlobalConfig, GlobalStrings};
use crate::value::DateTimeKind;
use crate::{Error, ErrorKind, OwnedName, Result};

const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";

/// How closely the schema follows the examples. See the [module documentation](self).
///
/// ```
/// use exi::dom::learn::Fit;
/// assert_eq!(Fit::default(), Fit::General);
/// ```
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    /// Built-in types only.
    #[default]
    General,
    /// Also integer ranges and enumerations, from the values seen.
    Exact,
}

/// One schema document: its target namespace (`""` for none), the
/// location the other documents import it by, and its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LearnedSchema {
    pub namespace: String,
    pub location: String,
    pub text: String,
}

/// Learns a schema from example documents. See the [module documentation](self).
#[derive(Debug)]
pub struct Learner {
    fit: Fit,
    max_enum: usize,
    elements: Vec<ElemStats>,
    index: BTreeMap<String, BTreeMap<String, usize>>,
    /// Global attributes (namespaced): their values over every element.
    globals: BTreeMap<(String, String), Values>,
    /// The first document element's namespace.
    first_root: Option<String>,
    /// Prefixes the examples used, by URI, first one seen.
    prefixes: BTreeMap<String, String>,
    stack: Vec<Frame>,
}

impl Default for Learner {
    fn default() -> Self {
        Self {
            fit: Fit::default(),
            max_enum: 16,
            elements: Vec::new(),
            index: BTreeMap::new(),
            globals: BTreeMap::new(),
            first_root: None,
            prefixes: BTreeMap::new(),
            stack: Vec::new(),
        }
    }
}

#[derive(Debug, Default)]
struct ElemStats {
    uri: String,
    local: String,
    count: u64,
    attrs: Vec<AttrStats>,
    /// Values of instances with no child elements.
    text: Values,
    /// Instances with child elements.
    with_children: u64,
    /// Some instance had text that is not whitespace and child
    /// elements, or instances with text and instances with children.
    text_seen: bool,
    mixed: bool,
    nillable: bool,
    nilled: u64,
    model: Model,
}

#[derive(Debug, Default)]
struct AttrStats {
    uri: String,
    local: String,
    count: u64,
    values: Values,
}

/// What the child sequences of all instances allow.
#[derive(Debug)]
struct Model {
    /// Child element indexes in order of first appearance.
    names: Vec<usize>,
    /// a just before b, of the names' first runs, in some instance.
    /// Each instance is a chain, so these pairs order all of it.
    before: BTreeSet<(usize, usize)>,
    /// Instances in which each name appears.
    present: BTreeMap<usize, u64>,
    repeats: BTreeSet<usize>,
    /// Still a sequence: no name in two runs of one instance, and no
    /// order conflicts.
    sequence: bool,
}

impl Default for Model {
    fn default() -> Self {
        Model {
            names: Vec::new(),
            before: BTreeSet::new(),
            present: BTreeMap::new(),
            repeats: BTreeSet::new(),
            sequence: true,
        }
    }
}

#[derive(Debug)]
struct Frame {
    elem: usize,
    /// Runs of children: element index and count.
    runs: Vec<(usize, u64)>,
    text: String,
    text_nonws: bool,
    nilled: bool,
    attrs: Vec<usize>,
}

/// Which lexical types every value seen fits.
const BOOL: u8 = 1;
const INT: u8 = 2;
const DECIMAL: u8 = 4;
const DOUBLE: u8 = 8;
const DATETIME: u8 = 16;
const DATE: u8 = 32;
const TIME: u8 = 64;

#[derive(Debug)]
struct Values {
    count: u64,
    fits: u8,
    /// Integer range; `None` once a value is beyond i64.
    range: Option<(i64, i64)>,
    negative: bool,
    /// Candidate enumeration values, while there are few.
    distinct: BTreeSet<String>,
    many: bool,
}

impl Default for Values {
    fn default() -> Self {
        Values {
            count: 0,
            fits: 0x7F,
            range: None,
            negative: false,
            distinct: BTreeSet::new(),
            many: false,
        }
    }
}

impl Values {
    fn add(&mut self, v: &str, max_enum: usize) {
        let first = self.count == 0;
        self.count += 1;
        // Test only the types no earlier value ruled out.
        let open = self.fits;
        let mut fits = 0;
        if open & BOOL != 0
            && matches!(
                v.trim_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\r')),
                "true" | "false"
            )
        {
            fits |= BOOL;
        }
        let int = if open & INT != 0 { lexical::parse_int(v) } else { None };
        match int {
            Some(Ok(i)) => {
                fits |= INT;
                self.negative |= i < 0;
                if first {
                    self.range = Some((i, i));
                } else if let Some((lo, hi)) = &mut self.range {
                    *lo = (*lo).min(i);
                    *hi = (*hi).max(i);
                }
            }
            Some(Err((neg, _))) => {
                fits |= INT;
                self.negative |= neg;
                self.range = None;
                self.many = true;
                self.distinct.clear();
            }
            None => {}
        }
        if open & DECIMAL != 0 && lexical::parse_decimal(v).is_some() {
            fits |= DECIMAL;
        }
        if open & DOUBLE != 0 && lexical::parse_float(v).is_some() {
            fits |= DOUBLE;
        }
        for (bit, kind) in [
            (DATETIME, DateTimeKind::DateTime),
            (DATE, DateTimeKind::Date),
            (TIME, DateTimeKind::Time),
        ] {
            if open & bit != 0 && lexical::parse_datetime(v, kind).is_some() {
                fits |= bit;
            }
        }
        self.fits &= fits;
        if self.fits & INT == 0 {
            self.range = None;
        }
        if !self.many {
            let candidate = !v.is_empty()
                && v.trim_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\r'))
                    == v;
            if !candidate {
                self.many = true;
                self.distinct.clear();
            } else if !self.distinct.contains(v) {
                if self.distinct.len() >= max_enum {
                    self.many = true;
                    self.distinct.clear();
                } else {
                    self.distinct.insert(v.to_string());
                }
            }
        }
    }
}

/// A simple type: a built-in name, or a restriction of one.
enum Simple {
    Builtin(&'static str),
    Range(&'static str, i64, i64),
    Enumeration(Vec<String>),
}

impl Learner {
    /// Starts with no examples and the default fit.
    ///
    /// ```
    /// use exi::{ErrorKind, dom::learn::Learner};
    /// let learned = Learner::new();
    /// assert!(learned.schemas().is_empty());
    /// assert_eq!(learned.grammars().unwrap_err().kind(), ErrorKind::State);
    /// ```
    pub fn new() -> Self {
        Self::default()
    }

    /// How closely to follow the examples. Default [`Fit::General`].
    /// The fit is applied when the schemas are written.
    ///
    /// ```
    /// use exi::dom::learn::{Fit, Learner};
    /// let mut learned = Learner::new();
    /// learned.xml(b"<temperature>21</temperature>")?;
    /// assert!(learned.schemas()[0].text.contains(r#"type="xs:unsignedInt""#));
    /// let exact = learned.fit(Fit::Exact);
    /// assert!(exact.schemas()[0].text.contains(r#"<xs:maxInclusive value="21"/>"#));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn fit(mut self, f: Fit) -> Self {
        self.fit = f;
        self
    }

    /// The most distinct values an enumeration may have under
    /// [`Fit::Exact`]. Default 16. A slot with more values is not an
    /// enumeration. Candidates must occur at least twice on average.
    ///
    /// ```
    /// use exi::dom::learn::{Fit, Learner};
    /// let xml = br#"<log><e level="info"/><e level="warn"/><e level="info"/><e level="warn"/></log>"#;
    /// let mut default = Learner::default().fit(Fit::Exact);
    /// let mut capped = Learner::new().fit(Fit::Exact).max_enumeration(1);
    /// default.xml(xml)?;
    /// capped.xml(xml)?;
    /// assert!(default.schemas()[0].text.contains(r#"<xs:enumeration value="info"/>"#));
    /// assert!(capped.schemas()[0].text.contains(r#"name="level" type="xs:string""#));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn max_enumeration(mut self, n: usize) -> Self {
        self.max_enum = n;
        self
    }

    /// Learns from a document tree.
    ///
    /// ```
    /// use exi::dom::{Document, learn::Learner};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let doc = Document::parse_xml(&strings, b"<reading unit=\"C\">21.5</reading>")?;
    /// let mut learned = Learner::new();
    /// learned.document(&doc)?;
    /// assert!(learned.schemas()[0].text.contains(r#"<xs:extension base="xs:decimal">"#));
    /// # Ok::<(), exi::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// `ErrorKind::State` for a document with no root element.
    pub fn document(&mut self, doc: &Document<'_>) -> Result<()> {
        let root = doc.root().ok_or_else(|| {
            Error::new(ErrorKind::State, "a document with no root element")
        })?;
        // Open elements: the next child of each to visit.
        self.open(doc, root)?;
        let mut next = alloc::vec![doc.first_child(root)];
        while let Some(top) = next.last_mut() {
            let Some(n) = *top else {
                next.pop();
                self.end()?;
                continue;
            };
            *top = doc.next_sibling(n);
            match doc.kind(n) {
                NodeKind::Element => {
                    self.open(doc, n)?;
                    next.push(doc.first_child(n));
                }
                NodeKind::Text | NodeKind::EntityReference => {
                    self.characters(&text_of(doc, n)?);
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Learns from one whole XML document: [`Document::parse_xml`],
    /// then [`document`](Self::document).
    ///
    /// # Errors
    ///
    /// The XML parser's errors (`ErrorKind::Xml` for a document that is
    /// not well-formed). Nothing is learned from a document with an
    /// error.
    ///
    /// ```
    /// use exi::{ErrorKind, dom::learn::Learner};
    /// let mut learned = Learner::new();
    /// let error = learned.xml(b"<reading></other>").unwrap_err();
    /// assert_eq!(error.kind(), ErrorKind::Xml);
    /// assert!(learned.schemas().is_empty());
    /// ```
    pub fn xml(&mut self, xml: &[u8]) -> Result<()> {
        let strings = GlobalStrings::new(GlobalConfig::new())?;
        let doc = Document::parse_xml(&strings, xml)?;
        self.document(&doc)
    }

    /// The start of an element: its name, namespace declarations and
    /// attributes.
    fn open(&mut self, doc: &Document<'_>, n: NodeId) -> Result<()> {
        let name = doc.name(n).ok_or_else(|| {
            Error::new(ErrorKind::State, "an element with no name")
        })?;
        let i = self.elem(name.uri(), name.local_name());
        self.elements[i].count += 1;
        match self.stack.last_mut() {
            Some(p) => match p.runs.last_mut() {
                Some((c, k)) if *c == i => *k += 1,
                _ => p.runs.push((i, 1)),
            },
            None => {
                if self.first_root.is_none() {
                    self.first_root = Some(name.uri().to_string());
                }
            }
        }
        if let Some(p) = name.prefix() {
            self.prefixes
                .entry(name.uri().to_string())
                .or_insert_with(|| p.to_string());
        }
        self.stack.push(Frame {
            elem: i,
            runs: Vec::new(),
            text: String::new(),
            text_nonws: false,
            nilled: false,
            attrs: Vec::new(),
        });
        for (prefix, uri) in doc.namespaces(n) {
            if let Some(p) = prefix.filter(|p| !p.is_empty()) {
                self.prefixes
                    .entry(uri.to_string())
                    .or_insert_with(|| p.to_string());
            }
        }
        for a in doc.attributes(n) {
            let name = doc.name(a).ok_or_else(|| {
                Error::new(ErrorKind::State, "an attribute with no name")
            })?;
            self.attribute(name.uri(), name.local_name(), &text_of(doc, a)?);
        }
        Ok(())
    }

    fn attribute(&mut self, uri: &str, local: &str, text: &str) {
        let max_enum = self.max_enum;
        let Some(f) = self.stack.last_mut() else { return };
        if uri == XSI {
            if local == "nil"
                && matches!(lexical::parse_bool(text), Some((true, _)))
            {
                f.nilled = true;
                self.elements[f.elem].nillable = true;
            }
            return;
        }
        let e = &mut self.elements[f.elem];
        let ai = match e
            .attrs
            .iter()
            .position(|a| a.uri == uri && a.local == local)
        {
            Some(i) => i,
            None => {
                e.attrs.push(AttrStats {
                    uri: uri.into(),
                    local: local.into(),
                    ..AttrStats::default()
                });
                e.attrs.len() - 1
            }
        };
        if !f.attrs.contains(&ai) {
            f.attrs.push(ai);
            e.attrs[ai].count += 1;
        }
        if uri.is_empty() {
            e.attrs[ai].values.add(text, max_enum);
        } else {
            self.globals
                .entry((uri.into(), local.into()))
                .or_default()
                .add(text, max_enum);
        }
    }

    fn characters(&mut self, text: &str) {
        if let Some(f) = self.stack.last_mut() {
            if text.bytes().any(|b| !matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
            {
                f.text_nonws = true;
            }
            f.text.push_str(text);
        }
    }

    fn elem(&mut self, uri: &str, local: &str) -> usize {
        if let Some(&i) =
            self.index.get(uri).and_then(|names| names.get(local))
        {
            return i;
        }
        self.elements.push(ElemStats {
            uri: uri.into(),
            local: local.into(),
            ..ElemStats::default()
        });
        let i = self.elements.len() - 1;
        self.index.entry(uri.into()).or_default().insert(local.into(), i);
        i
    }

    fn end(&mut self) -> Result<()> {
        let f = self.stack.pop().ok_or_else(|| {
            Error::new(ErrorKind::State, "EndElement with no element open")
        })?;
        let max_enum = self.max_enum;
        let e = &mut self.elements[f.elem];
        if f.nilled {
            e.nilled += 1;
            return Ok(());
        }
        if f.runs.is_empty() {
            e.text.add(&f.text, max_enum);
            if f.text_nonws {
                e.text_seen = true;
            }
        } else {
            e.with_children += 1;
            if f.text_nonws {
                e.mixed = true;
            }
            let m = &mut e.model;
            let mut seen: BTreeSet<usize> = BTreeSet::new();
            let mut last = None;
            for &(c, n) in &f.runs {
                if !seen.insert(c) {
                    m.sequence = false;
                } else {
                    if let Some(b) = last {
                        m.before.insert((b, c));
                    }
                    last = Some(c);
                    if !m.present.contains_key(&c) {
                        m.names.push(c);
                    }
                }
                if n > 1 {
                    m.repeats.insert(c);
                }
            }
            for c in seen {
                *m.present.entry(c).or_insert(0) += 1;
            }
        }
        Ok(())
    }

    // ----- the plan -----

    /// The declarations of each schema document, the first one for the
    /// first document element's namespace.
    fn plan(&self) -> Vec<Decls> {
        let order = self.namespace_order();
        let prefix = self.prefix_map(&order);
        order
            .iter()
            .enumerate()
            .map(|(i, ns)| {
                let location = if i == 0 {
                    "schema.xsd".into()
                } else if ns.is_empty() {
                    "schema-none.xsd".into()
                } else {
                    format!("schema-{}.xsd", prefix[ns])
                };
                let mut d = Decls {
                    ns: ns.clone(),
                    prefix: prefix.get(ns).cloned(),
                    location,
                    refs: BTreeSet::new(),
                    types: Vec::new(),
                    elements: Vec::new(),
                    attributes: Vec::new(),
                };
                let mut elems: Vec<&ElemStats> =
                    self.elements.iter().filter(|e| e.uri == *ns).collect();
                elems.sort_by(|a, b| a.local.cmp(&b.local));
                for e in elems {
                    let decl = self.element_decl(e, &mut d);
                    d.elements.push(decl);
                }
                for ((u, l), v) in &self.globals {
                    if u == ns {
                        let ty =
                            d.simple(self.simple(v), &format!("{l}-value"));
                        d.attributes.push((l.clone(), ty));
                    }
                }
                // Every namespace referred to, this one included.
                d.refs.insert(ns.clone());
                d
            })
            .collect()
    }

    fn element_decl(&self, e: &ElemStats, d: &mut Decls) -> ElemDecl {
        let children = e.with_children > 0;
        let text_only = !children && e.text_seen;
        let mixed = children && (e.mixed || e.text_seen);
        let mut attrs: Vec<&AttrStats> = e.attrs.iter().collect();
        attrs.sort_by(|a, b| (&a.local, &a.uri).cmp(&(&b.local, &b.uri)));
        let value = format!("{}-value", e.local);
        if text_only && attrs.is_empty() {
            return ElemDecl {
                local: e.local.clone(),
                nillable: e.nillable,
                body: Body::Simple(d.simple(self.simple(&e.text), &value)),
            };
        }
        let attrs = attrs
            .iter()
            .map(|a| {
                let ty = if a.uri.is_empty() {
                    let name = format!("{}-{}", e.local, a.local);
                    Some(d.simple(self.simple(&a.values), &name))
                } else {
                    d.refs.insert(a.uri.clone());
                    None
                };
                AttrDecl {
                    uri: a.uri.clone(),
                    local: a.local.clone(),
                    ty,
                    required: a.count == e.count,
                }
            })
            .collect();
        let content = if text_only {
            ContentDecl::Simple(d.simple(self.simple(&e.text), &value))
        } else if children {
            let m = &e.model;
            // Name order, so the examples' order does not matter.
            let mut names = m.names.clone();
            names.sort_by_key(|&c| {
                (&self.elements[c].local, &self.elements[c].uri)
            });
            let order =
                if m.sequence { topo(&names, &m.before) } else { None };
            let sequence = order.is_some();
            let items = order
                .unwrap_or(names)
                .into_iter()
                .map(|c| {
                    let ce = &self.elements[c];
                    d.refs.insert(ce.uri.clone());
                    ChildDecl {
                        uri: ce.uri.clone(),
                        local: ce.local.clone(),
                        optional: m.present.get(&c).copied().unwrap_or(0)
                            < e.count - e.nilled,
                        repeats: m.repeats.contains(&c),
                    }
                })
                .collect();
            if sequence {
                ContentDecl::Sequence(items)
            } else {
                ContentDecl::Choice(items)
            }
        } else {
            ContentDecl::Empty
        };
        ElemDecl {
            local: e.local.clone(),
            nillable: e.nillable,
            body: Body::Complex { mixed, attrs, content },
        }
    }

    fn namespace_order(&self) -> Vec<String> {
        // Namespaces: of elements and of global attributes.
        let mut spaces: BTreeSet<String> =
            self.elements.iter().map(|e| e.uri.clone()).collect();
        spaces.extend(self.globals.keys().map(|(u, _)| u.clone()));
        let mut order: Vec<String> = Vec::new();
        if let Some(f) = &self.first_root {
            order.push(f.clone());
        }
        order.extend(
            spaces.into_iter().filter(|s| Some(s) != self.first_root.as_ref()),
        );
        order
    }

    /// The prefix of each namespace in the schema documents: the
    /// examples' prefix where it is free and usable, else `ns1`, `ns2`,
    /// …
    fn prefix_map(&self, order: &[String]) -> BTreeMap<String, String> {
        let mut prefix = BTreeMap::new();
        prefix.insert(XML_NS.to_string(), "xml".to_string());
        let mut used: BTreeSet<String> = ["xs", "xml", "xmlns", "xsi"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        // The non-primary no-namespace document uses schema-none.xsd.
        if order.iter().skip(1).any(String::is_empty) {
            used.insert("none".into());
        }
        let mut k = 1;
        for ns in order {
            if ns.is_empty() || ns == XML_NS {
                continue;
            }
            let p = match self.prefixes.get(ns) {
                Some(p)
                    if !p.is_empty()
                        && crate::xml::chars::is_ncname(p)
                        && !used.contains(p) =>
                {
                    p.clone()
                }
                _ => loop {
                    let p = format!("ns{k}");
                    k += 1;
                    if !used.contains(&p) {
                        break p;
                    }
                },
            };
            used.insert(p.clone());
            prefix.insert(ns.clone(), p);
        }
        prefix
    }

    fn simple(&self, v: &Values) -> Simple {
        if v.count == 0 {
            return Simple::Builtin("string");
        }
        let exact = self.fit == Fit::Exact;
        if v.fits & BOOL != 0 {
            return Simple::Builtin("boolean");
        }
        if v.fits & INT != 0 {
            return match v.range {
                Some((lo, hi)) if exact => Simple::Range(
                    if lo >= 0 { "nonNegativeInteger" } else { "integer" },
                    lo,
                    hi,
                ),
                Some((lo, hi)) if lo >= 0 => {
                    Simple::Builtin(if hi <= u32::MAX as i64 {
                        "unsignedInt"
                    } else {
                        "unsignedLong"
                    })
                }
                Some((lo, hi)) => Simple::Builtin(
                    if lo >= i32::MIN as i64 && hi <= i32::MAX as i64 {
                        "int"
                    } else {
                        "long"
                    },
                ),
                None if !v.negative => Simple::Builtin("nonNegativeInteger"),
                None => Simple::Builtin("integer"),
            };
        }
        for (bit, name) in [
            (DECIMAL, "decimal"),
            (DOUBLE, "double"),
            (DATETIME, "dateTime"),
            (DATE, "date"),
            (TIME, "time"),
        ] {
            if v.fits & bit != 0 {
                return Simple::Builtin(name);
            }
        }
        if exact
            && !v.many
            && !v.distinct.is_empty()
            && v.count >= 2 * v.distinct.len() as u64
        {
            let trimmed = v.distinct.iter().all(|k| {
                !k.is_empty()
                    && k.trim_matches(|c| {
                        matches!(c, ' ' | '\t' | '\n' | '\r')
                    }) == k
            });
            if trimmed {
                return Simple::Enumeration(
                    v.distinct.iter().cloned().collect(),
                );
            }
        }
        Simple::Builtin("string")
    }

    // ----- writing the schemas -----

    /// The schema documents, the first one for the first document
    /// element's namespace.
    ///
    /// ```
    /// use exi::dom::learn::Learner;
    /// let mut learned = Learner::new();
    /// learned.xml(br#"<root xmlns="urn:root" xmlns:none="urn:child"><item xmlns=""/><none:item/></root>"#)?;
    /// let docs = learned.schemas();
    /// assert_eq!(docs[0].namespace, "urn:root");
    /// assert_eq!(docs.len(), 3);
    /// let files: std::collections::BTreeSet<_> = docs.iter().map(|d| &d.location).collect();
    /// assert_eq!(files.len(), docs.len());
    /// learned.grammars()?;
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn schemas(&self) -> Vec<LearnedSchema> {
        let plan = self.plan();
        let locations: BTreeMap<&str, &str> = plan
            .iter()
            .map(|d| (d.ns.as_str(), d.location.as_str()))
            .collect();
        let prefixes: BTreeMap<&str, &str> = plan
            .iter()
            .filter_map(|d| Some((d.ns.as_str(), d.prefix.as_deref()?)))
            .chain([(XML_NS, "xml")])
            .collect();
        plan.iter()
            .map(|d| LearnedSchema {
                namespace: d.ns.clone(),
                location: d.location.clone(),
                text: d.text(&prefixes, &locations),
            })
            .collect()
    }

    /// The grammars of the learned schema, for strict streams of
    /// documents like the examples. They are the grammars the XSD
    /// compiler makes from [`schemas`](Self::schemas), built without
    /// reading that text.
    ///
    /// ```
    /// use exi::dom::learn::Learner;
    /// let mut learned = Learner::new();
    /// learned.xml(br#"<temperature xmlns="urn:sensor">21</temperature>"#)?;
    /// learned.xml(br#"<alarm xmlns="urn:alarm">true</alarm>"#)?;
    /// let grammars = learned.grammars()?;
    /// assert!(grammars.name_id("urn:sensor", "temperature").is_some());
    /// assert!(grammars.name_id("urn:alarm", "alarm").is_some());
    /// # Ok::<(), exi::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// `ErrorKind::State` when no document has been learned, and the
    /// errors of building grammars (a content model with too many
    /// states).
    pub fn grammars(&self) -> Result<GrammarSet> {
        let plan = self.plan();
        if plan.is_empty() {
            return Err(Error::new(
                ErrorKind::State,
                "no document has been learned",
            ));
        }
        let mut b = GrammarSet::builder();
        let base = Builtins::new(&mut b);
        // Named simple types and their type grammars, derived from
        // their built-in bases as the XSD compiler derives them.
        let mut named: BTreeMap<(&str, &str), (SimpleTypeId, TypeId)> =
            BTreeMap::new();
        for d in &plan {
            for t in &d.types {
                let base_st = base.simple[t.base];
                let mut info = base.info[base_st.0 as usize].clone();
                match &t.facets {
                    Facets::Range(lo, hi) => {
                        if info.prim == Prim::Integer {
                            let (lo, hi) = (*lo as i128, *hi as i128);
                            info.min =
                                Some(info.min.map_or(lo, |m| m.max(lo)));
                            info.max =
                                Some(info.max.map_or(hi, |m| m.min(hi)));
                        }
                        info.rep = rep_for(&info);
                    }
                    Facets::Enumeration(values) => {
                        info.rep = Representation::Enumeration {
                            values: values
                                .iter()
                                .map(|v| v.as_str().into())
                                .collect(),
                            base: base_st,
                        };
                        info.enum_base = Some(base_st);
                    }
                }
                let name = OwnedName::new(&d.ns, &t.name);
                let st = b.simple_type(Some(name.clone()), info.rep);
                let ty = b.reserve_type(Some(name));
                b.set_states(ty, simple_states(st));
                b.derives(ty, base.types[t.base]);
                named.insert((&d.ns, &t.name), (st, ty));
            }
        }
        let simple = |ns: &str, r: &TypeRef| match r {
            TypeRef::Builtin(n) => (base.simple[n], base.types[n]),
            TypeRef::Named(n) => named[&(ns, n.as_str())],
        };
        let mut global_attrs: BTreeMap<(&str, &str), SimpleTypeId> =
            BTreeMap::new();
        for d in &plan {
            for (l, r) in &d.attributes {
                b.name(OwnedName::new(&d.ns, l));
                global_attrs.insert((&d.ns, l), simple(&d.ns, r).0);
            }
            b.uri(&d.ns);
        }
        // Elements first, since content models refer to them; then the
        // states of their anonymous types.
        let mut elements: BTreeMap<(&str, &str), ElementId> = BTreeMap::new();
        let mut complex: Vec<(&str, TypeId, &Body)> = Vec::new();
        for d in &plan {
            for e in &d.elements {
                let ty = match &e.body {
                    Body::Simple(r) => simple(&d.ns, r).1,
                    Body::Complex { .. } => {
                        let ty = b.reserve_type(None);
                        complex.push((&d.ns, ty, &e.body));
                        ty
                    }
                };
                let id =
                    b.element(OwnedName::new(&d.ns, &e.local), ty, e.nillable);
                b.global(id);
                elements.insert((&d.ns, &e.local), id);
            }
        }
        for (ns, ty, body) in complex {
            let Body::Complex { mixed, attrs, content } = body else {
                continue;
            };
            let attrs = attrs
                .iter()
                .map(|a| AttrUse {
                    name: OwnedName::new(&a.uri, &a.local),
                    ty: match &a.ty {
                        Some(r) => simple(ns, r).0,
                        None => {
                            global_attrs[&(a.uri.as_str(), a.local.as_str())]
                        }
                    },
                    required: a.required,
                })
                .collect();
            let elem = |c: &ChildDecl, min: u64, max: Option<u64>| Particle {
                term: Term::Elem(alloc::vec![(
                    elements[&(c.uri.as_str(), c.local.as_str())],
                    OwnedName::new(&c.uri, &c.local),
                )]),
                min,
                max,
            };
            let (content, mixed) = match content {
                ContentDecl::Simple(r) => {
                    (Content::Simple(simple(ns, r).0), false)
                }
                ContentDecl::Empty => (Content::Empty, *mixed),
                ContentDecl::Sequence(items) => (
                    Content::Model(Particle {
                        term: Term::Seq(
                            items
                                .iter()
                                .map(|c| {
                                    let max =
                                        if c.repeats { None } else { Some(1) };
                                    elem(c, u64::from(!c.optional), max)
                                })
                                .collect(),
                        ),
                        min: 1,
                        max: Some(1),
                    }),
                    *mixed,
                ),
                ContentDecl::Choice(items) => (
                    Content::Model(Particle {
                        term: Term::Choice(
                            items
                                .iter()
                                .map(|c| elem(c, 1, Some(1)))
                                .collect(),
                        ),
                        min: 0,
                        max: None,
                    }),
                    *mixed,
                ),
            };
            let parts = Parts { attrs, wild: None, content, mixed };
            b.set_states(ty, assemble(&parts, base.string, MAX_STATES)?);
        }
        b.build()
    }
}

/// The text of a text node or entity reference, or an attribute's
/// value.
fn text_of<'d>(doc: &'d Document<'_>, n: NodeId) -> Result<Cow<'d, str>> {
    Ok(match doc.value(n) {
        Some(v) => match v.as_str() {
            Some(s) => Cow::Borrowed(s),
            None => Cow::Owned(crate::engine::lexical_string(&v)?),
        },
        None => Cow::Owned(doc.content(n)),
    })
}

// =======================================================================================
// The plan
// =======================================================================================

/// One schema document's declarations, in the order its text lists
/// them.
struct Decls {
    ns: String,
    /// The prefix of `ns` in every document; `None` for no namespace.
    prefix: Option<String>,
    location: String,
    /// The namespaces the declarations refer to, this one included.
    refs: BTreeSet<String>,
    /// Named restrictions, in the order they were first needed.
    types: Vec<NamedType>,
    elements: Vec<ElemDecl>,
    /// Global attributes: local name and type.
    attributes: Vec<(String, TypeRef)>,
}

/// A restriction of a built-in type.
struct NamedType {
    name: String,
    base: &'static str,
    facets: Facets,
}

enum Facets {
    Range(i64, i64),
    Enumeration(Vec<String>),
}

/// A simple type: a built-in's local name, or a named type in the same
/// document.
enum TypeRef {
    Builtin(&'static str),
    Named(String),
}

struct ElemDecl {
    local: String,
    nillable: bool,
    body: Body,
}

enum Body {
    /// Text only, no attributes.
    Simple(TypeRef),
    Complex {
        mixed: bool,
        attrs: Vec<AttrDecl>,
        content: ContentDecl,
    },
}

enum ContentDecl {
    /// Text only, beside attributes.
    Simple(TypeRef),
    Empty,
    Sequence(Vec<ChildDecl>),
    /// Any number of the children, in any order.
    Choice(Vec<ChildDecl>),
}

struct ChildDecl {
    uri: String,
    local: String,
    optional: bool,
    repeats: bool,
}

struct AttrDecl {
    uri: String,
    local: String,
    /// `None` for a reference to a global attribute.
    ty: Option<TypeRef>,
    required: bool,
}

impl Decls {
    /// A slot's type: a built-in, or a new named restriction called
    /// `name`, made unique in this document.
    fn simple(&mut self, s: Simple, name: &str) -> TypeRef {
        let (base, facets) = match s {
            Simple::Builtin(b) => return TypeRef::Builtin(b),
            Simple::Range(b, lo, hi) => (b, Facets::Range(lo, hi)),
            Simple::Enumeration(vs) => ("string", Facets::Enumeration(vs)),
        };
        let mut n = ncname(name);
        let mut i = 2;
        while self.types.iter().any(|t| t.name == n) {
            n = format!("{}{i}", ncname(name));
            i += 1;
        }
        self.types.push(NamedType { name: n.clone(), base, facets });
        TypeRef::Named(n)
    }

    /// The QName of a type in this document's text.
    fn type_name(&self, r: &TypeRef) -> String {
        match (r, &self.prefix) {
            (TypeRef::Builtin(b), _) => format!("xs:{b}"),
            (TypeRef::Named(n), Some(p)) => format!("{p}:{n}"),
            (TypeRef::Named(n), None) => n.clone(),
        }
    }

    fn text(
        &self,
        prefixes: &BTreeMap<&str, &str>,
        locations: &BTreeMap<&str, &str>,
    ) -> String {
        let qref = |uri: &str, local: &str| -> String {
            if uri.is_empty() {
                local.to_string()
            } else {
                format!("{}:{local}", prefixes[uri])
            }
        };
        let mut out = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xs:schema xmlns:xs=\"http://www.w3.org/2001/XMLSchema\"",
        );
        for u in &self.refs {
            if !u.is_empty() && u != XML_NS {
                let _ = write!(
                    out,
                    " xmlns:{}=\"{}\"",
                    prefixes[u.as_str()],
                    esc(u)
                );
            }
        }
        if !self.ns.is_empty() {
            let _ = write!(out, " targetNamespace=\"{}\"", esc(&self.ns));
        }
        out.push_str(" elementFormDefault=\"qualified\">\n");
        for u in &self.refs {
            if *u == self.ns {
                continue;
            }
            let location = esc(locations[u.as_str()]);
            if u.is_empty() {
                let _ = writeln!(
                    out,
                    "  <xs:import schemaLocation=\"{location}\"/>"
                );
            } else {
                let _ = writeln!(
                    out,
                    "  <xs:import namespace=\"{}\" schemaLocation=\"{location}\"/>",
                    esc(u)
                );
            }
        }
        for t in &self.types {
            let facets: String = match &t.facets {
                Facets::Range(lo, hi) => format!(
                    "      <xs:minInclusive value=\"{lo}\"/>\n      <xs:maxInclusive value=\"{hi}\"/>\n"
                ),
                Facets::Enumeration(vs) => vs
                    .iter()
                    .map(|x| {
                        format!(
                            "      <xs:enumeration value=\"{}\"/>\n",
                            esc(x)
                        )
                    })
                    .collect(),
            };
            let _ = write!(
                out,
                "  <xs:simpleType name=\"{}\">\n    <xs:restriction base=\"xs:{}\">\n{facets}    </xs:restriction>\n  </xs:simpleType>\n",
                t.name, t.base
            );
        }
        for e in &self.elements {
            let _ = write!(out, "  <xs:element name=\"{}\"", esc(&e.local));
            let nillable = if e.nillable { " nillable=\"true\"" } else { "" };
            let (mixed, attrs, content) = match &e.body {
                Body::Simple(r) => {
                    let _ = writeln!(
                        out,
                        " type=\"{}\"{nillable}/>",
                        esc(&self.type_name(r))
                    );
                    continue;
                }
                Body::Complex { mixed, attrs, content } => {
                    (mixed, attrs, content)
                }
            };
            let _ = writeln!(out, "{nillable}>");
            if *mixed {
                out.push_str("    <xs:complexType mixed=\"true\">\n");
            } else {
                out.push_str("    <xs:complexType>\n");
            }
            let simple = matches!(content, ContentDecl::Simple(_));
            let ind = if simple { "        " } else { "      " };
            let mut attr_text = String::new();
            for a in attrs {
                let required =
                    if a.required { " use=\"required\"" } else { "" };
                let _ = match &a.ty {
                    Some(r) => writeln!(
                        attr_text,
                        "{ind}<xs:attribute name=\"{}\" type=\"{}\"{required}/>",
                        esc(&a.local),
                        esc(&self.type_name(r))
                    ),
                    None => writeln!(
                        attr_text,
                        "{ind}<xs:attribute ref=\"{}\"{required}/>",
                        esc(&qref(&a.uri, &a.local))
                    ),
                };
            }
            let (open, close, items, sequence) = match content {
                ContentDecl::Simple(r) => {
                    let _ = write!(
                        out,
                        "      <xs:simpleContent>\n        <xs:extension base=\"{}\">\n{attr_text}        </xs:extension>\n      </xs:simpleContent>\n",
                        esc(&self.type_name(r))
                    );
                    out.push_str("    </xs:complexType>\n  </xs:element>\n");
                    continue;
                }
                ContentDecl::Empty => ("", "", &[][..], false),
                ContentDecl::Sequence(items) => (
                    "      <xs:sequence>\n",
                    "      </xs:sequence>\n",
                    &items[..],
                    true,
                ),
                ContentDecl::Choice(items) => (
                    "      <xs:choice minOccurs=\"0\" maxOccurs=\"unbounded\">\n",
                    "      </xs:choice>\n",
                    &items[..],
                    false,
                ),
            };
            out.push_str(open);
            for c in items {
                let _ = write!(
                    out,
                    "        <xs:element ref=\"{}\"",
                    esc(&qref(&c.uri, &c.local))
                );
                if sequence && c.optional {
                    out.push_str(" minOccurs=\"0\"");
                }
                if sequence && c.repeats {
                    out.push_str(" maxOccurs=\"unbounded\"");
                }
                out.push_str("/>\n");
            }
            out.push_str(close);
            out.push_str(&attr_text);
            out.push_str("    </xs:complexType>\n  </xs:element>\n");
        }
        for (l, r) in &self.attributes {
            let _ = writeln!(
                out,
                "  <xs:attribute name=\"{}\" type=\"{}\"/>",
                esc(l),
                esc(&self.type_name(r))
            );
        }
        out.push_str("</xs:schema>\n");
        out
    }
}

/// The child names in an order every instance follows, ties broken by
/// their order in `names`; `None` when the instances disagree.
fn topo(
    names: &[usize],
    before: &BTreeSet<(usize, usize)>,
) -> Option<Vec<usize>> {
    // Kahn's algorithm, the ready names taken in `names` order.
    let rank: BTreeMap<usize, usize> =
        names.iter().enumerate().map(|(i, &n)| (n, i)).collect();
    let mut preds = vec![0usize; names.len()];
    for (_, b) in before {
        preds[rank[b]] += 1;
    }
    let mut ready: BTreeSet<usize> =
        (0..names.len()).filter(|&i| preds[i] == 0).collect();
    let mut out = Vec::with_capacity(names.len());
    while let Some(i) = ready.pop_first() {
        let n = names[i];
        out.push(n);
        for (_, b) in before.range((n, 0)..=(n, usize::MAX)) {
            let j = rank[b];
            preds[j] -= 1;
            if preds[j] == 0 {
                ready.insert(j);
            }
        }
    }
    (out.len() == names.len()).then_some(out)
}

/// A name made an NCName: other characters become `_`.
fn ncname(s: &str) -> String {
    let mut out: String = s
        .chars()
        .map(|c| {
            if crate::xml::chars::is_name_char(c) && c != ':' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if !out
        .chars()
        .next()
        .is_some_and(|c| crate::xml::chars::is_name_start(c) && c != ':')
    {
        out.insert(0, '_');
    }
    out
}

/// Text for an attribute value in double quotes.
fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '"' => o.push_str("&quot;"),
            '\t' => o.push_str("&#9;"),
            '\n' => o.push_str("&#10;"),
            '\r' => o.push_str("&#13;"),
            c => o.push(c),
        }
    }
    o
}

#[cfg(all(test, feature = "std", feature = "xsd", feature = "exig"))]
mod tests {
    use super::*;
    use crate::xsd::XsdCompiler;

    /// The fixture documents that parse, by path.
    fn examples() -> Vec<(std::path::PathBuf, Vec<u8>)> {
        let mut out = Vec::new();
        let mut dirs = alloc::vec![std::path::PathBuf::from("fixtures/input")];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p
                    .extension()
                    .is_some_and(|x| x == "xml" || x == "svg" || x == "xhtml")
                {
                    let xml = std::fs::read(&p).unwrap();
                    if Learner::new().xml(&xml).is_ok() {
                        out.push((p, xml));
                    }
                }
            }
        }
        out.sort();
        out
    }

    fn compiled(l: &Learner) -> Result<GrammarSet> {
        let docs = l.schemas();
        let mut c = XsdCompiler::new();
        for d in &docs {
            c = c.document(&d.location, d.text.as_bytes());
        }
        c.compile_documents(docs.iter().map(|d| d.location.as_str()))
    }

    /// The grammars built from the plan are the grammars the XSD
    /// compiler makes from the plan's text: one document at a time, and
    /// all of them at once.
    #[test]
    fn grammars_match_compiled_schemas() {
        let examples = examples();
        assert!(examples.len() > 20, "{} examples", examples.len());
        for fit in [Fit::General, Fit::Exact] {
            let mut all = Learner::new().fit(fit);
            for (p, xml) in &examples {
                let mut one = Learner::new().fit(fit);
                one.xml(xml).unwrap();
                all.xml(xml).unwrap();
                assert_eq!(
                    one.grammars().unwrap().digest().unwrap(),
                    compiled(&one).unwrap().digest().unwrap(),
                    "{} {fit:?}",
                    p.display()
                );
            }
            assert_eq!(
                all.grammars().unwrap().digest().unwrap(),
                compiled(&all).unwrap().digest().unwrap(),
                "all {fit:?}"
            );
        }
    }
}
