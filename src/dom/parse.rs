// src/dom/parse.rs
//
// XML text straight into a document tree
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! [`Document::parse_xml`](super::Document::parse_xml) reads the common
//! case here: the whole document is in one slice, so the reader in
//! `xml::whole` builds the tree directly, without session string
//! tables. For anything that reader leaves to
//! [`XmlReader`](crate::xml::XmlReader) this returns `None`, and the
//! caller parses the document again with `XmlReader`.

use alloc::vec::Vec;
use core::ptr;

use super::raw::*;
use super::{Document, XmlParseOptions, append_raw};
use crate::strings::{GlobalStrings, StrId, Uri};
use crate::xml::reader::XML_NS;
use crate::xml::whole::{self, Lines, Qname, Target};

/// The ids the tree stores for a name.
#[derive(Clone, Copy)]
struct Ids {
    local: u32,
    local_ptr: *const u8,
    /// The prefix's id, `NO_ID` for none.
    prefix_id: u32,
}

/// The tree being built, as `DocumentBuilder` would build it.
struct Tree<'s, 'g> {
    doc: Document<'g>,
    strings: &'g GlobalStrings,
    /// The id of `""`, the URI of names in no namespace.
    no_uri: u32,
    /// The `xml` namespace, once an `xml:` attribute used it.
    xml_ns: Option<(*mut RawNs, u32)>,
    prefixes: Vec<(&'s str, u32)>,
    /// The last attribute of the newest element.
    last: *mut RawAttr,
    /// The text, for line numbers when they are counted.
    lines: Option<(&'s str, Lines)>,
}

/// The document `xml` as `XmlReader` with comments, PIs and the DOCTYPE
/// reported would make it, or `None` to leave it to `XmlReader`.
pub(super) fn parse<'g>(
    strings: &'g GlobalStrings,
    xml: &[u8],
    opts: &XmlParseOptions,
) -> Option<Document<'g>> {
    let s = whole::text(xml, &opts.limits)?;
    let mut doc = Document::new(strings);
    doc.reserve_for_xml(s.as_bytes());
    let no_uri = doc.intern_uri("").ok()?.index();
    let mut t = Tree {
        doc,
        strings,
        no_uri,
        xml_ns: None,
        prefixes: Vec::new(),
        last: ptr::null_mut(),
        lines: opts.lines.then(|| (&s[..], Lines::new())),
    };
    let opts = whole::Options {
        ignore_blanks: opts.ignore_blanks,
        comments: opts.comments,
        pis: opts.pis,
        split_text: false,
        limits: opts.limits,
    };
    whole::read(&s, opts, &mut t)?;
    t.doc.shrink_slots();
    Some(t.doc)
}

impl<'s> Tree<'s, '_> {
    /// Appends a new comment or PI under `parent`, or the document.
    fn place(&mut self, parent: Option<*mut RawNode>, n: super::NodeId) {
        let parent = parent.unwrap_or_else(|| self.doc.doc_ptr().cast());
        let p = self.doc.p(n);
        // SAFETY: a new node appended to a live element or the
        // document.
        unsafe { append_raw(parent as *mut RawCommon, p) };
    }

    /// The prefix id for `prefix`, interned and held once.
    fn prefix_id(&mut self, prefix: &'s str) -> Option<u32> {
        if let Some(&(_, id)) =
            self.prefixes.iter().find(|(p, _)| *p == prefix)
        {
            return Some(id);
        }
        let id = self.doc.intern_prefix(prefix).ok()?.index();
        self.prefixes.push((prefix, id));
        Some(id)
    }
}

impl<'s> Target<'s> for Tree<'s, '_> {
    type Name = Ids;
    type El = *mut RawNode;
    /// The declaration and its URI's id.
    type Ns = (*mut RawNs, u32);
    /// URI and local name ids.
    type Key = (u32, u32);

    fn name(&mut self, prefix: &'s str, local: &'s str) -> Option<Ids> {
        let id = self.doc.intern_local(local).ok()?;
        let prefix_id =
            if prefix.is_empty() { NO_ID } else { self.prefix_id(prefix)? };
        Some(Ids {
            local: id.index(),
            local_ptr: self.strings.locals().resolve_cstr(id),
            prefix_id,
        })
    }

    #[inline]
    fn element(
        &mut self,
        parent: Option<*mut RawNode>,
        name: &Qname<'s, Ids>,
        at: usize,
    ) -> Option<*mut RawNode> {
        let line = match &mut self.lines {
            Some((s, lines)) => lines.line(s, at),
            None => 0,
        };
        // As `DocumentBuilder::start_ev` makes it.
        let p = self.doc.alloc_node(EXI_ELEMENT_NODE);
        let el = p as *mut RawNode;
        let parent = parent.unwrap_or_else(|| self.doc.doc_ptr().cast());
        // SAFETY: a new element appended to a live element or the
        // document.
        unsafe {
            (*el).localId = name.t.local;
            (*el).name = name.t.local_ptr;
            (*el).line = line.min(u16::MAX as u32) as u16;
            append_raw(parent as *mut RawCommon, p);
            if name.t.prefix_id != NO_ID {
                swap_want_prefix_id(p, name.t.prefix_id);
            }
        }
        self.last = ptr::null_mut();
        Some(el)
    }

    fn declare(
        &mut self,
        el: *mut RawNode,
        prefix: &'s str,
        uri: &str,
    ) -> Option<(*mut RawNs, u32)> {
        let ns = self
            .doc
            .declare_raw(el, (!prefix.is_empty()).then_some(prefix), uri)
            .ok()?;
        // SAFETY: a new declaration.
        let uri_id = unsafe { (*ns).uriId };
        // Held once here for every element and attribute in it.
        self.doc.hold_uri(StrId::<Uri>::from_raw(uri_id));
        Some((ns, uri_id))
    }

    #[inline]
    fn element_ns(&mut self, el: *mut RawNode, ns: Option<(*mut RawNs, u32)>) {
        let (ns, uri) = ns.unwrap_or((ptr::null_mut(), self.no_uri));
        // SAFETY: the new element.
        unsafe {
            (*el).uriId = uri;
            (*el).ns = ns;
        }
    }

    fn xml_ns(&mut self) -> Option<(*mut RawNs, u32)> {
        if self.xml_ns.is_none() {
            let u = self.doc.intern_uri(XML_NS).ok()?.index();
            self.xml_ns = Some((self.doc.xml_ns().ok()?, u));
        }
        self.xml_ns
    }

    #[inline]
    fn key(
        &self,
        name: &Qname<'s, Ids>,
        ns: Option<(*mut RawNs, u32)>,
    ) -> (u32, u32) {
        (ns.map_or(self.no_uri, |n| n.1), name.t.local)
    }

    #[inline]
    fn attribute(
        &mut self,
        el: *mut RawNode,
        name: &Qname<'s, Ids>,
        ns: Option<(*mut RawNs, u32)>,
        value: &str,
    ) -> Option<()> {
        let (ns, uri) = ns.unwrap_or((ptr::null_mut(), self.no_uri));
        let (a, tp) = self.doc.alloc_attr_and_text();
        let ap = a as *mut RawAttr;
        // SAFETY: a new attribute on the new element, and its text.
        unsafe {
            (*ap).uriId = uri;
            (*ap).localId = name.t.local;
            (*ap).name = name.t.local_ptr;
            (*ap).ns = ns;
            (*ap).parent = el;
            if self.last.is_null() {
                (*el).properties = ap;
            } else {
                (*self.last).next = ap;
                (*ap).prev = self.last;
            }
            if name.t.prefix_id != NO_ID {
                swap_want_prefix_id(a, name.t.prefix_id);
            }
        }
        self.last = ap;
        self.doc.set_text(tp, value);
        // SAFETY: the text node under its attribute.
        unsafe { append_raw(a, tp) };
        Some(())
    }

    #[inline]
    fn tag_done(&mut self, _: *mut RawNode, _: bool) -> Option<()> {
        Some(())
    }

    #[inline]
    fn text(&mut self, el: *mut RawNode, text: &str, _: usize) -> Option<()> {
        let tp = self.doc.alloc_text_raw(text);
        // SAFETY: a new text node under the open element.
        unsafe { append_raw(el.cast(), tp) };
        Some(())
    }

    #[inline]
    fn end(&mut self, _: *mut RawNode, _: usize) -> Option<()> {
        Some(())
    }

    fn comment(
        &mut self,
        parent: Option<*mut RawNode>,
        text: &str,
        _: usize,
    ) -> Option<()> {
        let n = self.doc.new_comment(text);
        self.place(parent, n);
        Some(())
    }

    fn pi(
        &mut self,
        parent: Option<*mut RawNode>,
        target: &str,
        data: &str,
        _: usize,
    ) -> Option<()> {
        let n = self.doc.new_pi(target, data);
        self.place(parent, n);
        Some(())
    }
}
