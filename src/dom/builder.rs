// src/dom/builder.rs
//
// Trees from events
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! [`DocumentBuilder`]: an event sink that makes a tree.

use super::*;
use crate::stream::EventSink;
use crate::{Event, EventMeta};

/// Builds a [`Document`] from events: an [`EventSink`], so any reader
/// feeds it, a piece at a time.
///
/// ```
/// use exi::dom::DocumentBuilder;
/// use exi::strings::{GlobalConfig, GlobalStrings};
/// use exi::EventSink;
///
/// let strings = GlobalStrings::new(GlobalConfig::new())?;
/// let mut b = DocumentBuilder::new(&strings);
/// b.start_element("stream")?;
/// b.start_element("message")?;
/// b.attribute("to", "juliet@example.com")?;
/// b.end_element()?;
/// // The stream is still open, and the tree is usable: an XMPP server works this way.
/// let doc = b.document();
/// let stream = doc.root().unwrap();
/// assert_eq!(doc.child_element_count(stream), 1);
/// # Ok::<(), exi::Error>(())
/// ```
pub struct DocumentBuilder<'g> {
    pub(super) doc: Document<'g>,
    pub(super) stack: Vec<(NodeId, *mut RawNode)>,
    /// Set if the caller borrowed `document_mut` and may have removed
    /// an open element from the tree.
    pub(super) edited: bool,
    /// Last attribute appended to the open element (NULL when unknown
    /// or invalidated by `document_mut`), for O(1) attribute appends.
    pub(super) last_attr: *mut RawAttr,
    /// The open element's namespace is chosen after its NS events.
    pub(super) pending: bool,
    pub(super) text: String,
    pub(super) line: u32,
    pub(super) ignore_blanks: bool,
    pub(super) ended: bool,
}

impl<'g> DocumentBuilder<'g> {
    ///
    /// ```
    /// use exi::{Event, EventSink, dom::DocumentBuilder};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut builder = DocumentBuilder::new(&strings);
    /// assert!(builder.document().root().is_none());
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn new(strings: &'g GlobalStrings) -> DocumentBuilder<'g> {
        DocumentBuilder {
            doc: Document::new(strings),
            stack: Vec::new(),
            edited: false,
            last_attr: ptr::null_mut(),
            pending: false,
            text: String::new(),
            line: 0,
            ignore_blanks: false,
            ended: false,
        }
    }

    /// Leave out text that is whitespace only, such as indentation
    /// (libxml2's `XML_PARSE_NOBLANKS`). Off by default.
    ///
    /// ```
    /// # use exi::{dom::DocumentBuilder, strings::{GlobalConfig, GlobalStrings}, EventSink};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut builder = DocumentBuilder::new(&strings).ignore_blanks(true);
    /// builder.start_element("reading")?;
    /// builder.text("\n  ")?;
    /// builder.start_element("value")?;
    /// builder.text("2")?;
    /// builder.text("1")?;
    /// builder.end_element()?;
    /// builder.end_element()?;
    /// let doc = builder.into_document();
    /// let root = doc.root().unwrap();
    /// let value = doc.first_element_child(root).unwrap();
    /// assert_eq!(doc.children(root).count(), 1);
    /// assert_eq!(doc.children(value).count(), 1);
    /// assert_eq!(doc.content(value), "21");
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn ignore_blanks(mut self, on: bool) -> Self {
        self.ignore_blanks = on;
        self
    }

    /// The tree so far. Open elements are in it, without their end.
    ///
    /// ```
    /// use exi::{Event, EventSink, dom::DocumentBuilder};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut builder = DocumentBuilder::new(&strings);
    /// builder.start_element("root")?;
    /// assert_eq!(builder.document().root(), builder.current());
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn document(&self) -> &Document<'g> {
        &self.doc
    }

    /// Edits the tree built so far. If an edit removes an element
    /// the builder still has open, that element can no longer receive
    /// events. The builder reports `ErrorKind::State` when it reaches
    /// it.
    ///
    /// ```
    /// # use exi::{dom::DocumentBuilder, strings::{GlobalConfig, GlobalStrings}, ErrorKind, EventSink};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut builder = DocumentBuilder::new(&strings);
    /// builder.start_element("reading")?;
    /// let open = builder.current().unwrap();
    /// builder.document_mut().remove(open);
    /// assert_eq!(builder.current(), None);
    /// assert_eq!(builder.text("21").unwrap_err().kind(), ErrorKind::State);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn document_mut(&mut self) -> &mut Document<'g> {
        self.edited = true;
        self.last_attr = ptr::null_mut();
        &mut self.doc
    }

    /// The open element, if any.
    ///
    /// ```
    /// use exi::{Event, EventSink, dom::DocumentBuilder};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut builder = DocumentBuilder::new(&strings);
    /// assert_eq!(builder.current(), None);
    /// builder.start_element("root")?;
    /// assert!(builder.current().is_some());
    /// builder.end_element()?;
    /// assert_eq!(builder.current(), None);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn current(&self) -> Option<NodeId> {
        self.stack
            .last()
            .map(|&(id, _)| id)
            .filter(|&id| self.doc.contains(id))
    }

    /// The document, after its end.
    ///
    /// # Errors
    ///
    /// `ErrorKind::State` before `EndDocument`.
    ///
    /// ```
    /// use exi::{Event, EventSink, dom::DocumentBuilder};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut builder = DocumentBuilder::new(&strings);
    /// builder.start_element("root")?;
    /// builder.end_element()?;
    /// builder.event(&Event::EndDocument)?;
    /// assert!(builder.finish()?.root().is_some());
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn finish(self) -> Result<Document<'g>> {
        if !self.ended {
            return Err(Error::new(
                ErrorKind::State,
                "the document has not ended",
            ));
        }
        Ok(self.doc)
    }

    /// The tree, ended or not: open elements stay as they are.
    ///
    /// ```
    /// use exi::{Event, EventSink, dom::DocumentBuilder};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut builder = DocumentBuilder::new(&strings);
    /// builder.start_element("root")?;
    /// builder.text("partial")?;
    /// let doc = builder.into_document();
    /// assert_eq!(doc.content(doc.root().unwrap()), "partial");
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn into_document(mut self) -> Document<'g> {
        if let Ok(open) = self.open_element() {
            let _ = self.flush(open);
            let _ = self.settle(open);
        }
        self.doc
    }

    /// An event with its position: the start tag's line goes to `line`.
    ///
    /// ```
    /// use exi::{Event, EventSink, dom::DocumentBuilder};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut builder = DocumentBuilder::new(&strings);
    /// let mut meta = exi::EventMeta::default();
    /// meta.position.line = 7;
    /// builder.event_at(&Event::StartElement(exi::Name::new("", "root")), Some(&meta))?;
    /// let doc = builder.into_document();
    /// let node = doc.raw(doc.root().unwrap()).cast::<exi::dom::raw::RawNode>();
    /// // The root is a live element owned by doc.
    /// assert_eq!(unsafe { (*node).line }, 7);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn event_at(
        &mut self,
        ev: &Event<'_>,
        meta: Option<&EventMeta>,
    ) -> Result<()> {
        if let Some(m) = meta {
            self.line = m.position.line;
        }
        self.event(ev)
    }

    /// Whether nothing has been built yet, so a whole document may be
    /// parsed into a new tree instead.
    #[cfg(feature = "xml")]
    pub(super) fn is_fresh(&self) -> bool {
        self.stack.is_empty()
            && !self.ended
            && self.text.is_empty()
            && self.doc.d().raw.children.is_null()
            && self.doc.d().raw.intSubset.is_null()
    }
}

impl EventSink for DocumentBuilder<'_> {
    fn event(&mut self, ev: &Event<'_>) -> Result<()> {
        if self.ended {
            return Err(Error::new(
                ErrorKind::State,
                "an event after the end of the document",
            ));
        }
        let open = self.open_element()?;
        match ev {
            Event::StartDocument | Event::SelfContained => Ok(()),
            Event::StartElement(n) => self.start_ev(open, *n),
            Event::Namespace(d) => self.ns_ev(open, d),
            Event::Attribute(n, v) => self.attribute_ev(open, *n, v),
            Event::Characters(v) => self.characters(open, v),
            Event::EndElement(name) => {
                let el = open.ok_or_else(|| {
                    Error::new(ErrorKind::State, "an end with no element open")
                })?;
                if !name.is("", "") {
                    let matched =
                        if let Some(g) = name.global_for(self.doc.strings()) {
                            // SAFETY: `el` is a live open element.
                            unsafe {
                                (*el).uriId == g.uri.index()
                                    && (*el).localId == g.local.index()
                            }
                        } else {
                            let (id, _) =
                                *self.stack.last().expect("open element");
                            self.doc.name(id).is_some_and(|n| {
                                n.is(name.uri(), name.local_name())
                            })
                        };
                    if !matched {
                        return Err(Error::new(
                            ErrorKind::State,
                            "end element name does not match",
                        ));
                    }
                }
                self.flush(open)?;
                self.settle(open)?;
                self.stack.pop();
                self.last_attr = ptr::null_mut();
                Ok(())
            }
            Event::Comment(t) => self.leaf(open, |doc| doc.new_comment(t)),
            Event::ProcessingInstruction { target, data } => {
                self.leaf(open, |doc| doc.new_pi(target, data))
            }
            Event::EntityReference(name) => {
                self.leaf(open, |doc| doc.new_entity_ref(name))
            }
            Event::Doctype(d) => {
                self.doc.set_doctype(*d);
                Ok(())
            }
            Event::EndDocument => {
                self.flush(open)?;
                if !self.stack.is_empty() {
                    return Err(Error::new(
                        ErrorKind::State,
                        "the document ended inside an element",
                    ));
                }
                self.ended = true;
                Ok(())
            }
        }
    }
}
