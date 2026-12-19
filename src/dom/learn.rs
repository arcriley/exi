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

mod build;
mod decls;
mod observe;
mod plan;
mod stats;
mod xsd;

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

use decls::{
    AttrDecl, Body, ChildDecl, ContentDecl, Decls, ElemDecl, Facets, Simple,
    TypeRef,
};
use observe::text_of;
use stats::{
    AttrStats, BOOL, DATE, DATETIME, DECIMAL, DOUBLE, ElemStats, Frame, INT,
    TIME, Values,
};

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
///
/// ```
/// use exi::dom::learn::Learner;
/// let mut learned = Learner::new();
/// learned.xml(br#"<a xmlns="urn:a"><b xmlns="urn:b">1</b></a>"#)?;
/// let schemas = learned.schemas();
/// assert_eq!((&*schemas[0].namespace, &*schemas[1].namespace), ("urn:a", "urn:b"));
/// // The first imports the second by its location.
/// assert!(schemas[0].text.contains(&format!("schemaLocation=\"{}\"", schemas[1].location)));
/// # Ok::<(), exi::Error>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LearnedSchema {
    pub namespace: String,
    pub location: String,
    pub text: String,
}

/// Learns a schema from example documents. See the [module documentation](self).
///
/// ```
/// use exi::dom::learn::Learner;
/// let mut learned = Learner::new();
/// learned.xml(b"<note><to>Ann</to></note>")?;
/// learned.xml(b"<note/>")?;                       // so `to` is optional
/// assert!(learned.schemas()[0].text.contains("minOccurs=\"0\""));
/// assert!(learned.grammars()?.is_schema_informed());
/// # Ok::<(), exi::Error>(())
/// ```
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
