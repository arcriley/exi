// src/dom/io.rs
//
// Conversion between document trees and events
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Trees from events and events from trees: layer 2 reads and writes
//! through layer 1.

use super::*;
use crate::stream::{EventSink, EventSource, Step};

impl<'g> Document<'g> {
    /// A document from every event of `source` (`xmlReadMemory` for any
    /// layer 1 reader: XML text, EXI, or your own). The source must
    /// have all its input; for input that arrives in pieces, feed a
    /// [`DocumentBuilder`].
    ///
    /// # Errors
    ///
    /// The source's errors; `ErrorKind::Truncated` if it needs more
    /// input.
    ///
    /// ```
    /// # #[cfg(feature = "xml")] {
    /// use exi::dom::Document;
    /// use exi::grammar::GrammarSet;
    /// use exi::strings::{GlobalConfig, GlobalStrings};
    /// use exi::{Coding, Options, Reader, ReaderConfig, Writer, WriterConfig};
    ///
    /// let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let set = GrammarSet::schemaless();
    /// let g = set.attach(&strings)?;
    /// let doc = Document::parse_xml(&strings, b"<note to='Tove'>Hello</note>")?;
    ///
    /// // To EXI, and back into a tree.
    /// let opts = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let mut w = Writer::new(Vec::new(), WriterConfig::new(opts, &g))?;
    /// doc.write(&mut w)?;
    /// let exi = w.into_sink();
    /// let mut r: Reader = Reader::new(ReaderConfig::new(&g))?;
    /// r.feed(&exi);
    /// r.end_input();
    /// let back = Document::read(&strings, &mut r)?;
    /// assert_eq!(back.to_xml()?, "<note to=\"Tove\">Hello</note>");
    /// # }
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn read(
        strings: &'g GlobalStrings,
        source: &mut impl EventSource,
    ) -> Result<Document<'g>> {
        let mut b = DocumentBuilder::new(strings);
        loop {
            match source.next()? {
                Step::Event(e, meta) => b.event_at(&e, Some(&meta))?,
                Step::NeedInput => {
                    return Err(Error::new(
                        ErrorKind::Truncated,
                        "the source needs more input",
                    ));
                }
                Step::End => break,
            }
        }
        b.finish()
    }

    /// A document from XML text (`xmlReadMemory`). Comments, PIs and
    /// the DOCTYPE are kept.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let doc = Document::parse_xml(&strings, b"<root/>")?;
    /// assert_eq!(doc.node_name(doc.root().unwrap()), "root");
    /// # Ok::<(), exi::Error>(())
    /// ```
    #[cfg(feature = "xml")]
    pub fn parse_xml(
        strings: &'g GlobalStrings,
        xml: &[u8],
    ) -> Result<Document<'g>> {
        Self::parse_xml_opts(strings, xml, &XmlParseOptions::new())
    }

    /// As [`parse_xml`](Self::parse_xml), with options.
    ///
    /// ```
    /// use exi::dom::{Document, XmlParseOptions};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let opts = XmlParseOptions::new().ignore_blanks(true).comments(false);
    /// let doc = Document::parse_xml_opts(&strings, b"<r>\n  <a/><!--x-->\n</r>", &opts)?;
    /// assert_eq!(doc.children(doc.root().unwrap()).count(), 1);
    /// # Ok::<(), exi::Error>(())
    /// ```
    #[cfg(feature = "xml")]
    pub fn parse_xml_opts(
        strings: &'g GlobalStrings,
        xml: &[u8],
        opts: &XmlParseOptions,
    ) -> Result<Document<'g>> {
        // Most documents go straight into a tree; the rest, and every
        // error, take the streaming reader (`dom::parse`).
        if let Some(doc) = super::parse::parse(strings, xml, opts) {
            return Ok(doc);
        }
        let b = DocumentBuilder::new(strings).ignore_blanks(opts.ignore_blanks);
        Self::stream_xml(strings, xml, b, opts)
    }

    /// As [`parse_xml`](Self::parse_xml), with a configured builder.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// use exi::dom::DocumentBuilder;
    /// let builder = DocumentBuilder::new(&strings).ignore_blanks(true);
    /// let doc = Document::parse_xml_with(&strings, b"<root>  <child/>  </root>", builder)?;
    /// assert_eq!(doc.children(doc.root().unwrap()).count(), 1);
    /// # Ok::<(), exi::Error>(())
    /// ```
    #[cfg(feature = "xml")]
    pub fn parse_xml_with(
        strings: &'g GlobalStrings,
        xml: &[u8],
        b: DocumentBuilder<'g>,
    ) -> Result<Document<'g>> {
        let opts = XmlParseOptions::new().ignore_blanks(b.ignore_blanks);
        if b.is_fresh() {
            if let Some(doc) = super::parse::parse(strings, xml, &opts) {
                return Ok(doc);
            }
        }
        Self::stream_xml(strings, xml, b, &opts)
    }

    /// XML text through `XmlReader` into `b`.
    #[cfg(feature = "xml")]
    fn stream_xml(
        strings: &'g GlobalStrings,
        xml: &[u8],
        b: DocumentBuilder<'g>,
        opts: &XmlParseOptions,
    ) -> Result<Document<'g>> {
        let set = crate::grammar::GrammarSet::schemaless();
        Self::stream_xml_with(&set.attach(strings)?, xml, b, opts)
    }

    /// Parses XML with names seeded by an attached XSD or EXIG grammar.
    ///
    /// ```
    /// # #[cfg(feature = "xsd")] {
    /// use exi::{dom::{Document, XmlParseOptions}, grammar::GrammarSet};
    /// use exi::strings::{GlobalConfig, GlobalStrings};
    /// let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let set = GrammarSet::from_xsd(br#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema">
    ///     <xs:element name="reading" type="xs:int"/></xs:schema>"#)?;
    /// let g = set.attach(&strings)?;
    /// let doc = Document::parse_xml_with_grammars(&g, b"<reading>42</reading>", &XmlParseOptions::new())?;
    /// assert_eq!(doc.content(doc.root().unwrap()), "42");
    /// # }
    /// # Ok::<(), exi::Error>(())
    /// ```
    #[cfg(feature = "xml")]
    pub fn parse_xml_with_grammars(
        g: &crate::grammar::Grammars<'g>,
        xml: &[u8],
        opts: &XmlParseOptions,
    ) -> Result<Self> {
        // The tree keeps global ids, which do not depend on grammars.
        if let Some(doc) = super::parse::parse(g.strings(), xml, opts) {
            return Ok(doc);
        }
        let b = DocumentBuilder::new(g.strings())
            .ignore_blanks(opts.ignore_blanks);
        Self::stream_xml_with(g, xml, b, opts)
    }

    #[cfg(feature = "xml")]
    fn stream_xml_with(
        g: &crate::grammar::Grammars<'_>,
        xml: &[u8],
        mut b: DocumentBuilder<'g>,
        opts: &XmlParseOptions,
    ) -> Result<Document<'g>> {
        use crate::xml::{XmlConfig, XmlReader};
        let mut x: XmlReader = XmlReader::from_slice(
            XmlConfig::new()
                .limits(opts.limits)
                .report_comments(opts.comments)
                .report_pis(opts.pis)
                .report_doctype(true),
            g,
            xml,
        );
        b.doc.reserve_for_xml(xml);
        x.visit(|ev, meta| b.event_at(ev, opts.lines.then_some(meta)))?;
        let mut doc = b.finish()?;
        doc.shrink_slots();
        Ok(doc)
    }

    /// The direct parser alone: `None` where [`parse_xml`](Self::parse_xml)
    /// would use the streaming reader. For tests that compare the two.
    #[doc(hidden)]
    #[cfg(feature = "xml")]
    pub fn parse_xml_direct(
        strings: &'g GlobalStrings,
        xml: &[u8],
        opts: &XmlParseOptions,
    ) -> Option<Document<'g>> {
        super::parse::parse(strings, xml, opts)
    }

    /// Writes the document's events to `sink` (`xmlDocDump` for any
    /// layer 1 writer).
    ///
    /// ```
    /// use exi::{dom::Document, Event, EventSource, OwnedEvent, Step};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// let mut events: Vec<OwnedEvent> = Vec::new();
    /// doc.write(&mut events)?;
    /// assert_eq!(events.first(), Some(&OwnedEvent::StartDocument));
    /// assert_eq!(events.last(), Some(&OwnedEvent::EndDocument));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn write(&self, sink: &mut impl EventSink) -> Result<()> {
        self.events().send(sink)
    }

    /// Writes one element and everything inside it, with the namespace
    /// declarations it needs from its ancestors: a stanza from a
    /// stream.
    ///
    /// ```
    /// use exi::{dom::Document, Event, EventSource, OwnedEvent, Step};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// let mut events: Vec<OwnedEvent> = Vec::new();
    /// doc.write_subtree(root, &mut events)?;
    /// assert!(matches!(events.as_slice(), [OwnedEvent::StartElement(_), OwnedEvent::EndElement(_)]));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn write_subtree(
        &self,
        element: NodeId,
        sink: &mut impl EventSink,
    ) -> Result<()> {
        self.subtree_events(element).send(sink)
    }

    /// The document as XML text, without an XML declaration.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let doc = Document::parse_xml(&strings, b"<root/>")?;
    /// assert_eq!(doc.to_xml()?, "<root/>");
    /// # Ok::<(), exi::Error>(())
    /// ```
    #[cfg(feature = "xml")]
    pub fn to_xml(&self) -> Result<String> {
        let b = self.write_xml(crate::xml::XmlWriterConfig::new())?;
        String::from_utf8(b).map_err(|_| {
            Error::new(
                ErrorKind::Internal,
                "the XML writer wrote bytes that are not UTF-8",
            )
        })
    }

    /// The document as XML text with this writer configuration
    /// (`xmlDocDumpMemory`). The tree's own prefixes and declarations
    /// are written.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let doc = Document::parse_xml(&strings, b"<root/>")?;
    /// let cfg = exi::xml::XmlWriterConfig::new().declaration(true);
    /// assert!(doc.write_xml(cfg)?.starts_with(b"<?xml "));
    /// # Ok::<(), exi::Error>(())
    /// ```
    #[cfg(feature = "xml")]
    pub fn write_xml(
        &self,
        cfg: crate::xml::XmlWriterConfig,
    ) -> Result<Vec<u8>> {
        use crate::xml::{PrefixPolicy, XmlWriter};
        let mut w =
            XmlWriter::new(Vec::new(), cfg.prefixes(PrefixPolicy::FromEvents));
        self.write(&mut w)?;
        Ok(w.into_sink())
    }

    /// Builds a document from owned events, mainly for tests.
    ///
    /// ```
    /// use exi::{dom::Document, Event, EventSource, OwnedEvent, Step};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// let mut events: Vec<OwnedEvent> = Vec::new();
    /// doc.write(&mut events)?;
    /// let rebuilt = Document::from_events(&strings, &events)?;
    /// assert_eq!(rebuilt.node_name(rebuilt.root().unwrap()), "root");
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn from_events(
        strings: &'g GlobalStrings,
        events: &[crate::OwnedEvent],
    ) -> Result<Document<'g>> {
        let mut b = DocumentBuilder::new(strings);
        for e in events {
            b.event(&e.as_event())?;
        }
        b.finish()
    }
}
