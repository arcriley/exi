// src/dom/events.rs
//
// Events from trees
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! [`DocEvents`]: a tree as a source of events.

use super::*;
use crate::stream::{EventSink, EventSource, Step};
use crate::{Event, EventMeta, NsDecl};

#[derive(Clone, Copy)]
enum St {
    Start,
    Enter(*mut RawCommon),
    TopNs(*mut RawNode, usize),
    Ns(*mut RawNode, *mut RawNs),
    Attr(*mut RawNode, *mut RawAttr),
    Leave(*mut RawNode),
    EndDoc,
    Done,
}

/// A document's events, in document order: an [`EventSource`] from
/// [`Document::events`] or [`Document::subtree_events`].
///
/// ```
/// use exi::{EventSource, OwnedEvent, Step, dom::Document};
/// # use exi::strings::{GlobalConfig, GlobalStrings};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// let mut doc = Document::new(&strings);
/// let root = doc.new_element("a")?;
/// doc.set_root(root)?;
/// let mut events = doc.events();
/// assert!(matches!(events.next()?, Step::Event(e, _) if e.to_owned() == OwnedEvent::StartDocument));
/// # Ok::<(), exi::Error>(())
/// ```
pub struct DocEvents<'d, 'g> {
    doc: &'d Document<'g>,
    /// The element of a subtree; NULL for the whole document.
    top: *mut RawCommon,
    top_ns: Vec<*mut RawNs>,
    state: St,
    scratch: String,
}

impl DocEvents<'_, '_> {
    pub(super) fn send(mut self, sink: &mut impl EventSink) -> Result<()> {
        while let Step::Event(ev, _) = self.next()? {
            sink.event(&ev)?;
        }
        Ok(())
    }

    /// The state after node `p` is done.
    fn after(&self, p: *mut RawCommon) -> St {
        if p == self.top {
            return St::Done;
        }
        // SAFETY: live nodes of the borrowed document.
        unsafe {
            let next = (*p).next;
            if !next.is_null() {
                return St::Enter(next as *mut RawCommon);
            }
            let parent = (*p).parent;
            if parent.is_null() || (*parent).r#type == EXI_DOCUMENT_NODE {
                if self.top.is_null() { St::EndDoc } else { St::Done }
            } else {
                St::Leave(parent)
            }
        }
    }
}

impl EventSource for DocEvents<'_, '_> {
    fn next(&mut self) -> Result<Step<'_>> {
        let meta = EventMeta::default();
        let doc = self.doc;
        loop {
            // SAFETY: every pointer in the state is a live node of
            // `doc`, which is borrowed for the life of `self`, so the
            // strings returned live long enough.
            unsafe {
                match self.state {
                    St::Start => {
                        let first = (*doc.doc_ptr()).children;
                        self.state = if first.is_null() {
                            St::EndDoc
                        } else {
                            St::Enter(first as *mut RawCommon)
                        };
                        return Ok(Step::Event(Event::StartDocument, meta));
                    }
                    St::Enter(p) => match (*p).r#type {
                        EXI_ELEMENT_NODE => {
                            let el = p as *mut RawNode;
                            self.state =
                                if p == self.top && !self.top_ns.is_empty() {
                                    St::TopNs(el, 0)
                                } else {
                                    St::Ns(el, (*el).nsDef)
                                };
                            let name =
                                doc.name(doc.id(p)).unwrap_or(Name::local(""));
                            return Ok(Step::Event(
                                Event::StartElement(name),
                                meta,
                            ));
                        }
                        EXI_TEXT_NODE | EXI_CDATA_SECTION_NODE => {
                            self.state = self.after(p);
                            let v =
                                doc.value(doc.id(p)).unwrap_or(Value::Str(""));
                            return Ok(Step::Event(
                                Event::Characters(v),
                                meta,
                            ));
                        }
                        EXI_COMMENT_NODE => {
                            self.state = self.after(p);
                            let x = extra(p);
                            return Ok(Step::Event(
                                Event::Comment(x.text()),
                                meta,
                            ));
                        }
                        EXI_PI_NODE => {
                            self.state = self.after(p);
                            let x = extra(p);
                            let data = x.text();
                            return Ok(Step::Event(
                                Event::ProcessingInstruction {
                                    target: str_at((*p).name),
                                    data,
                                },
                                meta,
                            ));
                        }
                        EXI_ENTITY_REF_NODE => {
                            self.state = self.after(p);
                            return Ok(Step::Event(
                                Event::EntityReference(str_at((*p).name)),
                                meta,
                            ));
                        }
                        EXI_DTD_NODE => {
                            self.state = self.after(p);
                            if let Some(d) = doc.doctype() {
                                return Ok(Step::Event(
                                    Event::Doctype(d),
                                    meta,
                                ));
                            }
                        }
                        _ => self.state = self.after(p),
                    },
                    St::TopNs(el, i) => match self.top_ns.get(i) {
                        Some(&ns) => {
                            self.state = St::TopNs(el, i + 1);
                            return Ok(Step::Event(
                                Event::Namespace(ns_event(ns, el)),
                                meta,
                            ));
                        }
                        None => self.state = St::Attr(el, (*el).properties),
                    },
                    St::Ns(el, ns) => {
                        if ns.is_null() {
                            self.state = St::Attr(el, (*el).properties);
                        } else {
                            self.state = St::Ns(el, (*ns).next);
                            return Ok(Step::Event(
                                Event::Namespace(ns_event(ns, el)),
                                meta,
                            ));
                        }
                    }
                    St::Attr(el, a) => {
                        if a.is_null() {
                            self.state = if (*el).children.is_null() {
                                St::Leave(el)
                            } else {
                                St::Enter((*el).children as *mut RawCommon)
                            };
                        } else {
                            self.state = St::Attr(el, (*a).next);
                            let id = doc.id(a as *mut RawCommon);
                            let name = doc.name(id).unwrap_or(Name::local(""));
                            let v = match doc.value(id) {
                                Some(v) => v,
                                None => {
                                    self.scratch = doc.content(id);
                                    // The event borrows the scratch
                                    // buffer until the next call to
                                    // next().
                                    Value::Str(&self.scratch)
                                }
                            };
                            return Ok(Step::Event(
                                Event::Attribute(name, v),
                                meta,
                            ));
                        }
                    }
                    St::Leave(el) => {
                        self.state = self.after(el as *mut RawCommon);
                        let name = doc
                            .name(doc.id(el as *mut RawCommon))
                            .unwrap_or(Name::local(""));
                        return Ok(Step::Event(Event::EndElement(name), meta));
                    }
                    St::EndDoc => {
                        self.state = St::Done;
                        return Ok(Step::Event(Event::EndDocument, meta));
                    }
                    St::Done => return Ok(Step::End),
                }
            }
        }
    }
}

/// An NS event for a declaration on (or in scope at) `el`.
///
/// # Safety
///
/// `ns` and `el` are live.
unsafe fn ns_event<'a>(ns: *mut RawNs, el: *mut RawNode) -> NsDecl<'a> {
    // SAFETY: the caller's contract; the strings live in held table
    // entries.
    unsafe {
        NsDecl {
            prefix: str_at((*ns).prefix),
            uri: str_at((*ns).href),
            local_element_ns: (*el).ns == ns,
        }
    }
}

impl<'g> Document<'g> {
    /// The document as events: an [`EventSource`].
    ///
    /// ```
    /// use exi::{dom::Document, Event, EventSource, OwnedEvent, Step};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// let mut events = doc.events();
    /// assert!(matches!(events.next()?, Step::Event(Event::StartDocument, _)));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn events(&self) -> DocEvents<'_, 'g> {
        DocEvents {
            doc: self,
            top: ptr::null_mut(),
            top_ns: Vec::new(),
            state: St::Start,
            scratch: String::new(),
        }
    }

    /// One element as events (no StartDocument or EndDocument).
    /// Its first event is followed by all in-scope namespace bindings,
    /// including inherited bindings that do not name a node.
    ///
    /// ```
    /// use exi::{dom::Document, Event, EventSource, OwnedEvent, Step};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// let mut events = doc.subtree_events(root);
    /// assert!(matches!(events.next()?, Step::Event(Event::StartElement(_), _)));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn subtree_events(&self, element: NodeId) -> DocEvents<'_, 'g> {
        let p = self.p(element);
        // Declarations in scope at the element, nearest first, one per
        // prefix.
        let mut top_ns: Vec<*mut RawNs> = Vec::new();
        // SAFETY: walking live ancestors.
        unsafe {
            if (*p).r#type == EXI_ELEMENT_NODE {
                let mut e = p as *mut RawNode;
                while !e.is_null() && (*e).r#type == EXI_ELEMENT_NODE {
                    for ns in list((*e).nsDef) {
                        let prefix = ns_prefix(ns);
                        if !top_ns.iter().any(|&o| ns_prefix(o) == prefix) {
                            top_ns.push(ns);
                        }
                    }
                    e = (*e).parent;
                }
            }
        }
        DocEvents {
            doc: self,
            top: p,
            top_ns,
            state: St::Enter(p),
            scratch: String::new(),
        }
    }
}
