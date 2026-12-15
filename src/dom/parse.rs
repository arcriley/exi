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
//! case here: the whole document is in one slice, so names, values and
//! text are read where they lie and the tree is built directly, without
//! session string tables. It shares the [`XmlReader`](crate::xml::XmlReader)
//! lexer, declaration, reference and attribute rules.
//!
//! This reader accepts a subset of what `XmlReader` accepts and builds
//! the same tree. For anything else it returns `None` and the caller
//! parses the document again with `XmlReader`, which then also reports
//! any error. So there is one definition of well-formed XML, and errors
//! read the same whichever way a document is parsed.
//!
//! | Here | Left to `XmlReader` |
//! |---|---|
//! | UTF-8, with or without a byte order mark | UTF-16, any other declared encoding |
//! | `<?xml version="1.0"` with `encoding="UTF-8"` and `standalone` | other versions and declarations |
//! | elements, attributes, text, CDATA, comments, PIs | a DOCTYPE (entities, attribute defaults) |
//! | the five predefined entities and character references | any other entity reference |
//! | ASCII names | names with other characters |
//! | `xmlns` and `xmlns:p` for ordinary URIs, `xml:` attributes | the `xml` and `xmlns` prefixes and namespaces otherwise |
//! | input within `Limits::new()` | anything near a limit |
//! | well-formed input | every error |

use alloc::string::String;
use alloc::vec::Vec;
use core::ptr;

use hashbrown::HashMap;
use rustc_hash::FxBuildHasher;

use super::raw::*;
use super::{Document, XmlParseOptions, append_raw};
use crate::Limits;
use crate::strings::{GlobalStrings, StrId, Uri};
use crate::xml::chars::{is_ncname, is_space};
use crate::xml::reader::{self, AttrSpan, Cur, XML_NS, XMLNS_NS};
use crate::xml::scan;

/// Stop short of the session tables' `max_names`, so a document that
/// might reach it is left to `XmlReader`, which applies it exactly.
const NAME_BUDGET: usize = 30_000;

/// An element name met before: the ids the tree stores for it.
#[derive(Clone, Copy)]
struct Qname<'s> {
    prefix: &'s str,
    local: u32,
    local_ptr: *const u8,
    /// The prefix's id, `NO_ID` for none.
    prefix_id: u32,
}

/// A namespace declaration in scope.
struct Scope<'s> {
    prefix: &'s str,
    /// The declaration.
    ns: *mut RawNs,
    uri: u32,
    /// `xmlns=""`: no namespace.
    empty: bool,
}

/// An element whose end tag has not been read.
struct Open<'s> {
    el: *mut RawNode,
    /// Its name in the input, for the end tag.
    name: &'s str,
    /// `scopes.len()` before its declarations.
    scopes: usize,
}

struct Parser<'s, 'g> {
    cur: Cur<'s>,
    doc: Document<'g>,
    strings: &'g GlobalStrings,
    ignore_blanks: bool,
    /// Keep comments and PIs; count lines (`XmlParseOptions`).
    comments: bool,
    pis: bool,
    lines: bool,
    line: u32,
    /// Input before this offset is counted in `line`.
    counted: usize,
    stack: Vec<Open<'s>>,
    scopes: Vec<Scope<'s>>,
    names: HashMap<&'s [u8], Qname<'s>, FxBuildHasher>,
    attrs: Vec<AttrSpan>,
    value: String,
    /// `(uri, local)` of the current start tag's attributes.
    expanded: Vec<(u32, u32)>,
    /// Ordinary text stays in the input. Coalesced runs use `text`.
    run: &'s str,
    text: String,
    /// The id of `""`, the URI of names in no namespace.
    no_uri: u32,
    /// The id of the `xml` namespace, once an `xml:` attribute used it.
    xml_uri: Option<u32>,
    prefixes: Vec<(&'s str, u32)>,
    root_seen: bool,
    limits: Limits,
}

/// The document `xml` as `XmlReader` with comments, PIs and the DOCTYPE
/// reported would make it, or `None` to leave it to `XmlReader`.
pub(super) fn parse<'g>(
    strings: &'g GlobalStrings,
    xml: &[u8],
    opts: &XmlParseOptions,
) -> Option<Document<'g>> {
    // Only the session tables account for names shared across namespaces.
    if opts.limits.get_max_names() < Limits::new().get_max_names()
        || opts.limits.get_max_string_table_bytes()
            < Limits::new().get_max_string_table_bytes()
    {
        return None;
    }
    let xml = xml.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(xml);
    let input = scan::xml_utf8(xml)?;
    let normalized;
    let s = if xml.contains(&b'\r') {
        // XML 1.0 §2.11. A CR LF pair counts as one line end.
        normalized = input.replace("\r\n", "\n").replace('\r', "\n");
        &normalized
    } else {
        input
    };
    let mut doc = Document::new(strings);
    // Each `<` begins a node and is usually followed by text; each `=`
    // is an attribute and its text node. This slightly overestimates
    // (1-10 % on the benchmark documents), so the table never grows.
    doc.reserve_nodes(
        2 * (scan::count(s.as_bytes(), b'<')
            + scan::count(s.as_bytes(), b'=')),
    );
    let no_uri = doc.intern_uri("").ok()?.index();
    let mut p = Parser {
        cur: Cur { s, i: 0 },
        doc,
        strings,
        ignore_blanks: opts.ignore_blanks,
        comments: opts.comments,
        pis: opts.pis,
        lines: opts.lines,
        line: 1,
        counted: 0,
        stack: Vec::new(),
        scopes: Vec::new(),
        names: HashMap::with_hasher(FxBuildHasher),
        attrs: Vec::new(),
        value: String::new(),
        expanded: Vec::new(),
        run: "",
        text: String::new(),
        no_uri,
        xml_uri: None,
        prefixes: Vec::new(),
        root_seen: false,
        limits: opts.limits,
    };
    p.document()?;
    p.doc.shrink_slots();
    Some(p.doc)
}

impl<'s, 'g> Parser<'s, 'g> {
    /// The line offset `at` is on (counting from 1). Offsets only grow,
    /// so each byte is counted once.
    fn line_at(&mut self, at: usize) -> u32 {
        if !self.lines {
            return 0;
        }
        let n = scan::count(&self.cur.s.as_bytes()[self.counted..at], b'\n');
        self.line += n as u32;
        self.counted = at;
        self.line
    }

    fn document(&mut self) -> Option<()> {
        if self.cur.s.starts_with("<?xml")
            && self.cur.s[5..].starts_with(is_space)
        {
            self.cur.i = 5;
            reader::xml_decl(self.cur.until("?>")?, false).ok()?;
        }
        loop {
            if self.stack.is_empty() {
                self.cur.ws();
                if self.cur.rest().is_empty() {
                    return self.root_seen.then_some(());
                }
            }
            if !self.cur.eat("<") {
                if self.stack.is_empty() {
                    return None;
                }
                self.content()?;
                self.cur.i += 1;
            }
            match self.cur.s.as_bytes().get(self.cur.i)? {
                b'/' => {
                    self.cur.i += 1;
                    let open = self.stack.last()?;
                    if !self.cur.eat(open.name) {
                        return None;
                    }
                    self.cur.ws();
                    if !self.cur.eat(">") {
                        return None;
                    }
                    self.flush();
                    let open = self.stack.pop()?;
                    self.scopes.truncate(open.scopes);
                }
                b'?' => {
                    self.cur.i += 1;
                    let body = self.cur.until("?>")?;
                    let end = body.find(is_space).unwrap_or(body.len());
                    let target = &body[..end];
                    if !is_ncname(target) || target.eq_ignore_ascii_case("xml")
                    {
                        return None;
                    }
                    if self.pis {
                        self.flush();
                        let n = self.doc.new_pi(
                            target,
                            body[end..].trim_start_matches(is_space),
                        );
                        self.place(n);
                    }
                }
                b'!' => {
                    if self.cur.eat("!--") {
                        let text = self.cur.until("--")?;
                        if !self.cur.eat(">") {
                            return None;
                        }
                        if self.comments {
                            self.flush();
                            let n = self.doc.new_comment(text);
                            self.place(n);
                        }
                    } else if !self.stack.is_empty()
                        && self.cur.eat("![CDATA[")
                    {
                        let data = self.cur.until("]]>")?;
                        self.append(data)?;
                    } else {
                        return None;
                    }
                }
                _ => {
                    if self.stack.is_empty() {
                        if self.root_seen {
                            return None;
                        }
                        self.root_seen = true;
                    }
                    self.flush();
                    self.start_tag()?;
                }
            }
        }
    }

    /// Puts a new comment or PI under the open element, or the
    /// document.
    fn place(&mut self, n: super::NodeId) {
        let parent = match self.stack.last() {
            Some(o) => o.el as *mut RawCommon,
            None => self.doc.doc_ptr() as *mut RawCommon,
        };
        let p = self.doc.p(n);
        // SAFETY: a new node appended to a live element or the
        // document.
        unsafe { append_raw(parent, p) };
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

    /// The ids for a QName, interned and held once per document.
    #[inline]
    fn name(&mut self, q: &'s str) -> Option<Qname<'s>> {
        if let Some(n) = self.names.get(q.as_bytes()) {
            return Some(*n);
        }
        if self.names.len() >= NAME_BUDGET || !q.is_ascii() {
            return None;
        }
        let (prefix, local) = reader::split_qname(q).ok()?;
        let id = self.doc.intern_local(local).ok()?;
        let prefix_id =
            if prefix.is_empty() { NO_ID } else { self.prefix_id(prefix)? };
        let n = Qname {
            prefix,
            local: id.index(),
            local_ptr: self.strings.locals().resolve_cstr(id),
            prefix_id,
        };
        self.names.insert(q.as_bytes(), n);
        Some(n)
    }

    /// The nearest declaration in scope for `prefix`.
    #[inline]
    fn scope(&self, prefix: &str) -> Option<&Scope<'s>> {
        self.scopes.iter().rev().find(|d| d.prefix == prefix)
    }

    /// After `<`: a start tag, and the element it opens.
    fn start_tag(&mut self) -> Option<()> {
        let tag_at = self.cur.i - 1;
        self.attrs.clear();
        let ((a, b), empty) = self.cur.start_tag(&mut self.attrs).ok()?;
        let s = self.cur.s;
        let q = &s[a..b];
        let name = self.name(q)?;
        let n = self.attrs.len();
        if n > self.limits.get_max_attributes() as usize
            || self.stack.len() as u32 + 1 > self.limits.get_max_depth()
        {
            return None;
        }
        let line = self.line_at(tag_at);
        // The element, as `DocumentBuilder::start_ev` makes it.
        let p = self.doc.alloc_node(EXI_ELEMENT_NODE);
        let el = p as *mut RawNode;
        let parent = match self.stack.last() {
            Some(o) => o.el as *mut RawCommon,
            None => self.doc.doc_ptr() as *mut RawCommon,
        };
        // SAFETY: a new element appended to a live element or the
        // document.
        unsafe {
            (*el).localId = name.local;
            (*el).name = name.local_ptr;
            (*el).line = line.min(u16::MAX as u32) as u16;
            append_raw(parent, p);
            if name.prefix_id != NO_ID {
                swap_want_prefix_id(p, name.prefix_id);
            }
        }
        let scopes = self.scopes.len();
        // Declarations, in order.
        for k in 0..n {
            let AttrSpan { name: (a, b), value: vs, clean } = self.attrs[k];
            let an = &s[a..b];
            let prefix = if an == "xmlns" {
                ""
            } else if let Some(p) = an.strip_prefix("xmlns:") {
                if !is_ncname(p) || !p.is_ascii() {
                    return None;
                }
                p
            } else {
                continue;
            };
            let uri = value_of(
                &s[vs.0..vs.1],
                clean,
                &mut self.value,
                &self.limits,
            )?;
            if matches!(prefix, "xml" | "xmlns")
                || matches!(uri, XML_NS | XMLNS_NS)
                || (!prefix.is_empty() && uri.is_empty())
            {
                return None;
            }
            let ns = self
                .doc
                .declare_raw(el, (!prefix.is_empty()).then_some(prefix), uri)
                .ok()?;
            // SAFETY: a new declaration.
            let uri_id = unsafe { (*ns).uriId };
            // Held once here for every element and attribute in it.
            self.doc.hold_uri(StrId::<Uri>::from_raw(uri_id));
            self.scopes.push(Scope {
                prefix,
                ns,
                uri: uri_id,
                empty: uri.is_empty(),
            });
        }
        // The element's namespace.
        let prefix = name.prefix;
        if prefix == "xml" || prefix == "xmlns" {
            return None;
        }
        let (uri, ns) = match self.scope(prefix) {
            Some(d) if !d.empty => (d.uri, d.ns),
            Some(_) | None if prefix.is_empty() => {
                (self.no_uri, ptr::null_mut())
            }
            _ => return None, // an undeclared prefix
        };
        // SAFETY: the new element.
        unsafe {
            (*el).uriId = uri;
            (*el).ns = ns;
        }
        // Attributes.
        let mut last: *mut RawAttr = ptr::null_mut();
        self.expanded.clear();
        for k in 0..n {
            let AttrSpan { name: (a, b), value: vs, clean } = self.attrs[k];
            let an = &s[a..b];
            if an == "xmlns" || an.starts_with("xmlns:") {
                continue;
            }
            let aname = self.name(an)?;
            let prefix = aname.prefix;
            let (uri, ns) = if prefix.is_empty() {
                (self.no_uri, ptr::null_mut())
            } else if prefix == "xml" {
                let u = match self.xml_uri {
                    Some(u) => u,
                    None => {
                        let u = self.doc.intern_uri(XML_NS).ok()?.index();
                        self.xml_uri = Some(u);
                        u
                    }
                };
                (u, self.doc.xml_ns().ok()?)
            } else {
                match self.scope(prefix) {
                    Some(d) if !d.empty => (d.uri, d.ns),
                    _ => return None,
                }
            };
            if self.expanded.contains(&(uri, aname.local)) {
                return None; // the same URI and local name twice
            }
            self.expanded.push((uri, aname.local));
            let v = value_of(
                &s[vs.0..vs.1],
                clean,
                &mut self.value,
                &self.limits,
            )?;
            let (a, tp) = self.doc.alloc_attr_and_text();
            let ap = a as *mut RawAttr;
            // SAFETY: a new attribute on the new element, and its text.
            unsafe {
                (*ap).uriId = uri;
                (*ap).localId = aname.local;
                (*ap).name = aname.local_ptr;
                (*ap).ns = ns;
                (*ap).parent = el;
                if last.is_null() {
                    (*el).properties = ap;
                } else {
                    (*last).next = ap;
                    (*ap).prev = last;
                }
                if aname.prefix_id != NO_ID {
                    swap_want_prefix_id(a, aname.prefix_id);
                }
            }
            last = ap;
            self.doc.set_text(tp, v);
            // SAFETY: the text node under its attribute.
            unsafe { append_raw(a, tp) };
        }
        if empty {
            self.scopes.truncate(scopes);
        } else {
            self.stack.push(Open { el, name: q, scopes });
        }
        Some(())
    }

    /// Read text to the next markup, coalescing references and CDATA.
    #[inline]
    fn content(&mut self) -> Option<()> {
        loop {
            let rest = self.cur.rest();
            let n = scan::find_any(rest.as_bytes(), *b"<&]");
            self.cur.i += n;
            self.append(&rest[..n])?;
            match rest.as_bytes().get(n)? {
                b'<' => return Some(()),
                b'&' => {
                    self.cur.i += 1;
                    let body = self.cur.until(";")?;
                    let c = reader::reference_char(body).ok()??;
                    self.text.push_str(self.run);
                    self.run = "";
                    self.text.push(c);
                    if self.text.len() as u64
                        > self.limits.get_max_value_chars()
                    {
                        return None;
                    }
                }
                _ if rest[n..].starts_with("]]>") => return None,
                _ => {
                    self.cur.i += 1;
                    self.append("]")?;
                }
            }
        }
    }

    #[inline]
    fn append(&mut self, s: &'s str) -> Option<()> {
        if self.run.is_empty() && self.text.is_empty() {
            self.run = s;
        } else {
            self.text.push_str(self.run);
            self.run = "";
            self.text.push_str(s);
        }
        ((self.run.len() + self.text.len()) as u64
            <= self.limits.get_max_value_chars())
        .then_some(())
    }

    #[inline]
    fn flush(&mut self) {
        if self.run.is_empty() && self.text.is_empty() {
            return;
        }
        let text = if self.run.is_empty() { &self.text[..] } else { self.run };
        if !self.ignore_blanks || !text.chars().all(is_space) {
            let parent = self.stack.last().expect("text inside element").el;
            let tp = self.doc.alloc_text_raw(text);
            // SAFETY: a new text node under the open element.
            unsafe { append_raw(parent.cast(), tp) };
        }
        self.run = "";
        self.text.clear();
    }
}

#[inline]
fn value_of<'a>(
    raw: &'a str,
    clean: bool,
    buf: &'a mut String,
    limits: &Limits,
) -> Option<&'a str> {
    let value = if clean {
        raw
    } else {
        reader::normalize_attribute(raw, buf, limits).ok()?
    };
    (value.len() as u64 <= limits.get_max_value_chars()).then_some(value)
}
