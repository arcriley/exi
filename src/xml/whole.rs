// src/xml/whole.rs
//
// XML text read in one pass from one slice
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! The common case of [`XmlReader`](super::XmlReader): the whole
//! document is in one slice, so names, values and text are read where
//! they lie, in one loop, and handed to a [`Target`]. The document
//! tree is one target. This shares the `XmlReader` lexer, declaration,
//! reference and attribute rules.
//!
//! This reader accepts a subset of what `XmlReader` accepts and gives
//! the same result. For anything else it returns `None` and the caller
//! reads the document again with `XmlReader`, which then also reports
//! any error. So there is one definition of well-formed XML, and errors
//! read the same whichever way a document is read.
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

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;

use hashbrown::HashMap;
use rustc_hash::FxBuildHasher;

use super::chars::{is_ncname, is_space};
use super::reader::{self, AttrSpan, Cur, XML_NS, XMLNS_NS};
use super::scan;
use crate::Limits;

/// Stop short of the session tables' `max_names`, so a document that
/// might reach it is left to `XmlReader`, which applies it exactly.
const NAME_BUDGET: usize = 30_000;

/// What the document is read into. Each method returns `None` to leave
/// the document to `XmlReader`.
pub(crate) trait Target<'s> {
    /// A name, as the target keeps it.
    type Name: Copy;
    /// An element the target made.
    type El: Copy;
    /// A namespace declaration in scope.
    type Ns: Copy;
    /// What makes two attributes of one tag the same.
    type Key: Copy + PartialEq;

    /// A name met for the first time.
    fn name(&mut self, prefix: &'s str, local: &'s str) -> Option<Self::Name>;
    /// A new element under `parent`, or the document for `None`, before
    /// its namespace is known. `line` is 0 unless lines are counted.
    fn element(
        &mut self,
        parent: Option<Self::El>,
        name: &Qname<'s, Self::Name>,
        line: u32,
    ) -> Option<Self::El>;
    /// A declaration on `el`; `prefix` is `""` for the default.
    fn declare(
        &mut self,
        el: Self::El,
        prefix: &'s str,
        uri: &str,
    ) -> Option<Self::Ns>;
    /// The namespace of `el`, after its declarations: `None` for none.
    fn element_ns(&mut self, el: Self::El, ns: Option<Self::Ns>);
    /// The `xml` namespace, for `xml:` attributes.
    fn xml_ns(&mut self) -> Option<Self::Ns>;
    fn key(
        &self,
        name: &Qname<'s, Self::Name>,
        ns: Option<Self::Ns>,
    ) -> Self::Key;
    fn attribute(
        &mut self,
        el: Self::El,
        name: &Qname<'s, Self::Name>,
        ns: Option<Self::Ns>,
        value: &str,
    ) -> Option<()>;
    fn text(&mut self, el: Self::El, text: &str) -> Option<()>;
    fn end(&mut self, el: Self::El) -> Option<()>;
    fn comment(&mut self, parent: Option<Self::El>, text: &str) -> Option<()>;
    fn pi(
        &mut self,
        parent: Option<Self::El>,
        target: &str,
        data: &str,
    ) -> Option<()>;
}

/// How to read: the options `XmlParseOptions` gives.
#[derive(Clone, Copy)]
pub(crate) struct Options {
    pub(crate) ignore_blanks: bool,
    /// Keep comments and PIs; count lines.
    pub(crate) comments: bool,
    pub(crate) pis: bool,
    pub(crate) lines: bool,
    pub(crate) limits: Limits,
}

/// A name met before.
#[derive(Clone, Copy)]
pub(crate) struct Qname<'s, N> {
    pub(crate) prefix: &'s str,
    #[allow(dead_code)] // for the event target
    pub(crate) local: &'s str,
    pub(crate) t: N,
}

/// A namespace declaration in scope.
struct Scope<'s, N> {
    prefix: &'s str,
    ns: N,
    /// `xmlns=""`: no namespace.
    empty: bool,
}

/// An element whose end tag has not been read.
struct Open<'s, E> {
    el: E,
    /// Its name in the input, for the end tag.
    name: &'s str,
    /// `scopes.len()` before its declarations.
    scopes: usize,
}

/// The text of `xml` to read here: UTF-8 without a byte order mark,
/// with line ends normalized, or `None` to leave it to `XmlReader`.
pub(crate) fn text<'a>(
    xml: &'a [u8],
    limits: &Limits,
) -> Option<Cow<'a, str>> {
    // Only the session tables account for names shared across
    // namespaces.
    if limits.get_max_names() < Limits::new().get_max_names()
        || limits.get_max_string_table_bytes()
            < Limits::new().get_max_string_table_bytes()
    {
        return None;
    }
    let xml = xml.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(xml);
    let input = scan::xml_utf8(xml)?;
    Some(if xml.contains(&b'\r') {
        // XML 1.0 §2.11. A CR LF pair counts as one line end.
        Cow::Owned(input.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(input)
    })
}

/// Reads the document `s`, from [`text`], into `t`.
pub(crate) fn read<'s, T: Target<'s>>(
    s: &'s str,
    opts: Options,
    t: &mut T,
) -> Option<()> {
    Parser {
        cur: Cur { s, i: 0 },
        t,
        opts,
        line: 1,
        counted: 0,
        stack: Vec::new(),
        scopes: Vec::new(),
        names: HashMap::default(),
        attrs: Vec::new(),
        value: String::new(),
        expanded: Vec::new(),
        run: "",
        text: String::new(),
        root_seen: false,
    }
    .document()
}

struct Parser<'s, 't, T: Target<'s>> {
    cur: Cur<'s>,
    t: &'t mut T,
    opts: Options,
    line: u32,
    /// Input before this offset is counted in `line`.
    counted: usize,
    stack: Vec<Open<'s, T::El>>,
    scopes: Vec<Scope<'s, T::Ns>>,
    names: HashMap<&'s [u8], Qname<'s, T::Name>, FxBuildHasher>,
    attrs: Vec<AttrSpan>,
    value: String,
    /// The current start tag's attributes.
    expanded: Vec<T::Key>,
    /// Ordinary text stays in the input. Coalesced runs use `text`.
    run: &'s str,
    text: String,
    root_seen: bool,
}

impl<'s, T: Target<'s>> Parser<'s, '_, T> {
    /// The line offset `at` is on (counting from 1). Offsets only grow,
    /// so each byte is counted once.
    fn line_at(&mut self, at: usize) -> u32 {
        if !self.opts.lines {
            return 0;
        }
        let n = scan::count(&self.cur.s.as_bytes()[self.counted..at], b'\n');
        self.line += n as u32;
        self.counted = at;
        self.line
    }

    fn parent(&self) -> Option<T::El> {
        self.stack.last().map(|o| o.el)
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
                    self.flush()?;
                    let open = self.stack.pop()?;
                    self.scopes.truncate(open.scopes);
                    self.t.end(open.el)?;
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
                    if self.opts.pis {
                        self.flush()?;
                        let data = body[end..].trim_start_matches(is_space);
                        self.t.pi(self.parent(), target, data)?;
                    }
                }
                b'!' => {
                    if self.cur.eat("!--") {
                        let text = self.cur.until("--")?;
                        if !self.cur.eat(">") {
                            return None;
                        }
                        if self.opts.comments {
                            self.flush()?;
                            self.t.comment(self.parent(), text)?;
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
                    self.flush()?;
                    self.start_tag()?;
                }
            }
        }
    }

    /// A QName, made by the target once per document.
    #[inline]
    fn name(&mut self, q: &'s str) -> Option<Qname<'s, T::Name>> {
        if let Some(n) = self.names.get(q.as_bytes()) {
            return Some(*n);
        }
        if self.names.len() >= NAME_BUDGET || !q.is_ascii() {
            return None;
        }
        let (prefix, local) = reader::split_qname(q).ok()?;
        let n = Qname { prefix, local, t: self.t.name(prefix, local)? };
        self.names.insert(q.as_bytes(), n);
        Some(n)
    }

    /// The nearest declaration in scope for `prefix`.
    #[inline]
    fn scope(&self, prefix: &str) -> Option<&Scope<'s, T::Ns>> {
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
        let limits = &self.opts.limits;
        if n > limits.get_max_attributes() as usize
            || self.stack.len() as u32 + 1 > limits.get_max_depth()
        {
            return None;
        }
        let line = self.line_at(tag_at);
        let el = self.t.element(self.parent(), &name, line)?;
        let scopes = self.scopes.len();
        // Declarations, in order.
        for k in 0..n {
            let attr = self.attrs[k];
            if !attr.declaration {
                continue;
            }
            let prefix = attr.declared_prefix(s).ok()?;
            if !prefix.is_ascii() {
                return None;
            }
            let AttrSpan { value: vs, clean, .. } = attr;
            let uri = value_of(
                &s[vs.0..vs.1],
                clean,
                &mut self.value,
                &self.opts.limits,
            )?;
            if matches!(prefix, "xml" | "xmlns")
                || matches!(uri, XML_NS | XMLNS_NS)
                || (!prefix.is_empty() && uri.is_empty())
            {
                return None;
            }
            let ns = self.t.declare(el, prefix, uri)?;
            self.scopes.push(Scope { prefix, ns, empty: uri.is_empty() });
        }
        // The element's namespace.
        let prefix = name.prefix;
        if prefix == "xml" || prefix == "xmlns" {
            return None;
        }
        let ns = match self.scope(prefix) {
            Some(d) if !d.empty => Some(d.ns),
            Some(_) | None if prefix.is_empty() => None,
            _ => return None, // an undeclared prefix
        };
        self.t.element_ns(el, ns);
        // Attributes.
        self.expanded.clear();
        for k in 0..n {
            let attr = self.attrs[k];
            if attr.declaration {
                continue;
            }
            let AttrSpan { name: (a, b), value: vs, clean, .. } = attr;
            let aname = self.name(&s[a..b])?;
            let prefix = aname.prefix;
            let ns = if prefix.is_empty() {
                None
            } else if prefix == "xml" {
                Some(self.t.xml_ns()?)
            } else {
                match self.scope(prefix) {
                    Some(d) if !d.empty => Some(d.ns),
                    _ => return None,
                }
            };
            let key = self.t.key(&aname, ns);
            if self.expanded.contains(&key) {
                return None; // the same URI and local name twice
            }
            self.expanded.push(key);
            let v = value_of(
                &s[vs.0..vs.1],
                clean,
                &mut self.value,
                &self.opts.limits,
            )?;
            self.t.attribute(el, &aname, ns, v)?;
        }
        if empty {
            self.scopes.truncate(scopes);
            self.t.end(el)?;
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
                        > self.opts.limits.get_max_value_chars()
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
            <= self.opts.limits.get_max_value_chars())
        .then_some(())
    }

    #[inline]
    fn flush(&mut self) -> Option<()> {
        if self.run.is_empty() && self.text.is_empty() {
            return Some(());
        }
        let text = if self.run.is_empty() { &self.text[..] } else { self.run };
        if !self.opts.ignore_blanks || !text.chars().all(is_space) {
            let el = self.stack.last().expect("text inside element").el;
            self.t.text(el, text)?;
        }
        self.run = "";
        self.text.clear();
        Some(())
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
