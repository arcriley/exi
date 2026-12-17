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
use crate::error::Position;
use crate::event::{Event, EventMeta, NsDecl};
use crate::name::Name;
use crate::value::{Value, ValueFlags};
use crate::{Error, Limits, Result};

/// Stop short of the session tables' `max_names` and
/// `max_string_table_bytes`, so a document that might reach them is
/// left to `XmlReader`, which applies them exactly. The session adds a
/// prefix per spelling, a URI per namespace, and a local name per
/// spelling in each namespace (a prefix bound to many URIs in turn), so
/// the bound is what all of those together could add.
const NAME_BUDGET: usize = 30_000;
const NAME_BYTE_BUDGET: usize = 32 << 20;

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
    /// its namespace is known. Offsets `at` are where in the text a
    /// thing begins.
    fn element(
        &mut self,
        parent: Option<Self::El>,
        name: &Qname<'s, Self::Name>,
        at: usize,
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
    /// The start tag of `el` is read; an empty element ends here too.
    fn tag_done(&mut self, el: Self::El, empty: bool) -> Option<()>;
    fn text(&mut self, el: Self::El, text: &str, at: usize) -> Option<()>;
    /// The end tag of `el`.
    fn end(&mut self, el: Self::El, at: usize) -> Option<()>;
    fn comment(
        &mut self,
        parent: Option<Self::El>,
        text: &str,
        at: usize,
    ) -> Option<()>;
    fn pi(
        &mut self,
        parent: Option<Self::El>,
        target: &str,
        data: &str,
        at: usize,
    ) -> Option<()>;
}

/// Line and column numbers (from 1) of offsets that only grow.
pub(crate) struct Lines {
    line: u32,
    column: u32,
    /// Text before this offset is counted.
    counted: usize,
}

impl Lines {
    pub(crate) fn new() -> Self {
        Lines { line: 1, column: 1, counted: 0 }
    }

    /// The line of offset `at`, without its column.
    #[cfg_attr(not(feature = "dom"), allow(dead_code))] // for trees
    pub(crate) fn line(&mut self, s: &str, at: usize) -> u32 {
        self.line +=
            scan::count(&s.as_bytes()[self.counted..at], b'\n') as u32;
        self.counted = at;
        self.line
    }

    /// The line and column of offset `at`. Columns count characters, so
    /// each UTF-8 leading byte starts one.
    pub(crate) fn line_column(&mut self, s: &str, at: usize) -> (u32, u32) {
        let b = &s.as_bytes()[self.counted..at];
        let chars =
            |b: &[u8]| b.iter().filter(|&&c| c & 0xc0 != 0x80).count() as u32;
        match b.iter().rposition(|&c| c == b'\n') {
            Some(i) => {
                self.line += scan::count(&b[..=i], b'\n') as u32;
                self.column = 1 + chars(&b[i + 1..]);
            }
            None => self.column += chars(b),
        }
        self.counted = at;
        (self.line, self.column)
    }
}

/// How to read.
#[derive(Clone, Copy)]
pub(crate) struct Options {
    pub(crate) ignore_blanks: bool,
    /// Keep comments and PIs.
    pub(crate) comments: bool,
    pub(crate) pis: bool,
    /// End text at comments and PIs that are not kept, as
    /// `XmlReader`'s events do. A tree joins the text around them.
    pub(crate) split_text: bool,
    pub(crate) limits: Limits,
}

/// A name met before.
#[derive(Clone, Copy)]
pub(crate) struct Qname<'s, N> {
    pub(crate) prefix: &'s str,
    pub(crate) local: &'s str,
    /// What the target made of it.
    #[cfg_attr(not(feature = "dom"), allow(dead_code))]
    // events need none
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
#[cfg_attr(not(feature = "dom"), allow(dead_code))] // for trees
pub(crate) fn text<'a>(
    xml: &'a [u8],
    limits: &Limits,
) -> Option<Cow<'a, str>> {
    if !within(limits) {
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

/// Whether `names` spellings of `name_bytes` and `uris` URIs of
/// `uri_bytes` stay within the budgets: every spelling's prefix, and
/// its local name in no namespace and in each URI.
fn within_budget(
    names: usize,
    name_bytes: usize,
    uris: usize,
    uri_bytes: usize,
) -> bool {
    let spaces = uris + 1;
    names.saturating_mul(spaces + 1).saturating_add(uris) < NAME_BUDGET
        && name_bytes.saturating_mul(spaces).saturating_add(uri_bytes)
            < NAME_BYTE_BUDGET
}

/// Whether `limits` leave the names of a document to this reader.
pub(crate) fn within(limits: &Limits) -> bool {
    // Only the session tables account for names shared across
    // namespaces.
    limits.get_max_names() >= Limits::new().get_max_names()
        && limits.get_max_string_table_bytes()
            >= Limits::new().get_max_string_table_bytes()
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
        stack: Vec::new(),
        scopes: Vec::new(),
        names: HashMap::default(),
        name_bytes: 0,
        uris: HashMap::default(),
        uri_bytes: 0,
        attrs: Vec::new(),
        value: String::new(),
        expanded: Vec::new(),
        run: "",
        text: String::new(),
        text_at: 0,
        root_seen: false,
    }
    .document()
}

struct Parser<'s, 't, T: Target<'s>> {
    cur: Cur<'s>,
    t: &'t mut T,
    opts: Options,
    stack: Vec<Open<'s, T::El>>,
    scopes: Vec<Scope<'s, T::Ns>>,
    names: HashMap<&'s [u8], Qname<'s, T::Name>, FxBuildHasher>,
    /// The bytes of the spellings in `names`.
    name_bytes: usize,
    /// The URIs declared, and their bytes.
    uris: HashMap<String, (), FxBuildHasher>,
    uri_bytes: usize,
    attrs: Vec<AttrSpan>,
    value: String,
    /// The current start tag's attributes.
    expanded: Vec<T::Key>,
    /// Ordinary text stays in the input. Coalesced runs use `text`.
    run: &'s str,
    text: String,
    /// Where the text in `run` and `text` begins.
    text_at: usize,
    root_seen: bool,
}

impl<'s, T: Target<'s>> Parser<'s, '_, T> {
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
                    let at = self.cur.i - 1;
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
                    self.t.end(open.el, at)?;
                }
                b'?' => {
                    let at = self.cur.i - 1;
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
                        self.t.pi(self.parent(), target, data, at)?;
                    } else if self.opts.split_text {
                        self.flush()?;
                    }
                }
                b'!' => {
                    let at = self.cur.i - 1;
                    if self.cur.eat("!--") {
                        let text = self.cur.until("--")?;
                        if !self.cur.eat(">") {
                            return None;
                        }
                        if self.opts.comments {
                            self.flush()?;
                            self.t.comment(self.parent(), text, at)?;
                        } else if self.opts.split_text {
                            self.flush()?;
                        }
                    } else if !self.stack.is_empty()
                        && self.cur.eat("![CDATA[")
                    {
                        let data = self.cur.until("]]>")?;
                        self.append(data, at)?;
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
        if !q.is_ascii() {
            return None;
        }
        self.name_bytes += q.len();
        if !self.within(self.names.len() + 1) {
            return None;
        }
        let (prefix, local) = reader::split_qname(q).ok()?;
        let n = Qname { prefix, local, t: self.t.name(prefix, local)? };
        self.names.insert(q.as_bytes(), n);
        Some(n)
    }

    /// Whether `names` spellings and the URIs declared stay within
    /// the budgets.
    fn within(&self, names: usize) -> bool {
        within_budget(names, self.name_bytes, self.uris.len(), self.uri_bytes)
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
        let el = self.t.element(self.parent(), &name, tag_at)?;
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
            if !uri.is_empty() && !self.uris.contains_key(uri) {
                self.uris.insert(uri.into(), ());
                self.uri_bytes += uri.len();
                let names = self.names.len();
                let (bytes, uris) = (self.name_bytes, self.uris.len());
                if !within_budget(names, bytes, uris, self.uri_bytes) {
                    return None;
                }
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
        self.t.tag_done(el, empty)?;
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
            let at = self.cur.i;
            let n = scan::find_any(rest.as_bytes(), *b"<&]");
            self.cur.i += n;
            self.append(&rest[..n], at)?;
            match rest.as_bytes().get(n)? {
                b'<' => return Some(()),
                b'&' => {
                    if self.run.is_empty() && self.text.is_empty() {
                        self.text_at = self.cur.i;
                    }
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
                    self.append("]", self.cur.i - 1)?;
                }
            }
        }
    }

    #[inline]
    fn append(&mut self, s: &'s str, at: usize) -> Option<()> {
        if self.run.is_empty() && self.text.is_empty() {
            self.run = s;
            self.text_at = at;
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
            self.t.text(el, text, self.text_at)?;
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

/// Events as [`XmlReader::visit`](super::XmlReader::visit) gives them,
/// with the same positions. A start tag is held until it is read
/// whole, so an error never splits one.
pub(crate) struct Events<'s, F> {
    s: &'s str,
    visit: F,
    /// Events handed to `visit`.
    pub(crate) delivered: u64,
    /// The `event` of positions, counted as `XmlReader` counts it: the
    /// events of a start tag share one position.
    pub(crate) events: u64,
    /// The `byte` of positions: all of the input, read at once.
    byte: u64,
    lines: Lines,
    depth: u32,
    /// Names of open elements, for their end tags.
    open: Vec<Name<'s>>,
    /// The start tag being read: where, its prefix and local name, its
    /// URI, declarations and attributes.
    tag_at: usize,
    tag: (&'s str, &'s str),
    tag_uri: &'s str,
    decls: Vec<(&'s str, &'s str)>,
    attrs: Vec<(Name<'s>, Val<'s>)>,
    /// Attribute values that are not in the text as they are.
    vals: String,
    /// What `visit` returned, when it failed.
    pub(crate) error: Option<Error>,
}

/// An attribute value: in the text, or a span of `vals`.
#[derive(Clone, Copy)]
enum Val<'s> {
    In(&'s str),
    Own(usize, usize),
}

fn xname<'s>(prefix: &'s str, local: &'s str, uri: &'s str) -> Name<'s> {
    let n = Name::new(uri, local);
    if prefix.is_empty() { n } else { n.with_prefix(prefix) }
}

impl<'s, F: FnMut(&Event<'_>, &EventMeta) -> Result<()>> Events<'s, F> {
    /// Events of the text `s` of an input of `byte` bytes.
    pub(crate) fn new(s: &'s str, byte: u64, visit: F) -> Self {
        Events {
            s,
            visit,
            delivered: 0,
            events: 0,
            byte,
            lines: Lines::new(),
            depth: 0,
            open: Vec::new(),
            tag_at: 0,
            tag: ("", ""),
            tag_uri: "",
            decls: Vec::new(),
            attrs: Vec::new(),
            vals: String::new(),
            error: None,
        }
    }

    /// Reads all of `s`, from the start of the document to its end.
    /// The line and column after the last character, as `XmlReader`
    /// reports them at the end.
    pub(crate) fn end(&mut self) -> (u32, u32) {
        self.lines.line_column(self.s, self.s.len())
    }

    pub(crate) fn read(&mut self, opts: Options) -> Option<()> {
        self.one(&Event::StartDocument, 0, 0)?;
        read(self.s, opts, self)?;
        self.one(&Event::EndDocument, self.s.len(), 0)
    }

    fn meta(&mut self, at: usize, depth: u32) -> EventMeta {
        let (line, column) = self.lines.line_column(self.s, at);
        EventMeta {
            depth,
            position: Position {
                byte: self.byte,
                bit: 0,
                event: self.events,
                line,
                column,
            },
            flags: ValueFlags::empty(),
        }
    }

    fn send(&mut self, ev: &Event<'_>, meta: &EventMeta) -> Option<()> {
        match (self.visit)(ev, meta) {
            Ok(()) => {
                self.delivered += 1;
                Some(())
            }
            Err(e) => {
                self.error = Some(e);
                None
            }
        }
    }

    /// An event with a position of its own.
    fn one(&mut self, ev: &Event<'_>, at: usize, depth: u32) -> Option<()> {
        let meta = self.meta(at, depth);
        self.send(ev, &meta)?;
        self.events += 1;
        Some(())
    }

    /// `v` as a slice of the text, if it is one.
    fn within(&self, v: &str) -> Option<&'s str> {
        if v.is_empty() {
            return Some("");
        }
        let at = (v.as_ptr() as usize).checked_sub(self.s.as_ptr() as usize)?;
        self.s.get(at..at + v.len()).filter(|t| t.as_ptr() == v.as_ptr())
    }
}

impl<'s, F: FnMut(&Event<'_>, &EventMeta) -> Result<()>> Target<'s>
    for Events<'s, F>
{
    type Name = ();
    type El = ();
    /// The URI.
    type Ns = &'s str;
    /// URI and local name.
    type Key = (&'s str, &'s str);

    fn name(&mut self, _: &'s str, _: &'s str) -> Option<()> {
        Some(())
    }

    fn element(
        &mut self,
        _: Option<()>,
        name: &Qname<'s, ()>,
        at: usize,
    ) -> Option<()> {
        self.tag_at = at;
        self.tag = (name.prefix, name.local);
        self.decls.clear();
        self.attrs.clear();
        self.vals.clear();
        Some(())
    }

    fn declare(
        &mut self,
        _: (),
        prefix: &'s str,
        uri: &str,
    ) -> Option<&'s str> {
        // A URI with references is rare: leave it to `XmlReader`.
        let uri = self.within(uri)?;
        self.decls.push((prefix, uri));
        Some(uri)
    }

    fn element_ns(&mut self, _: (), ns: Option<&'s str>) {
        self.tag_uri = ns.unwrap_or("");
    }

    fn xml_ns(&mut self) -> Option<&'s str> {
        Some(XML_NS)
    }

    fn key(&self, name: &Qname<'s, ()>, ns: Option<&'s str>) -> Self::Key {
        (ns.unwrap_or(""), name.local)
    }

    fn attribute(
        &mut self,
        _: (),
        name: &Qname<'s, ()>,
        ns: Option<&'s str>,
        value: &str,
    ) -> Option<()> {
        let v = match self.within(value) {
            Some(v) => Val::In(v),
            None => {
                let a = self.vals.len();
                self.vals.push_str(value);
                Val::Own(a, self.vals.len())
            }
        };
        let name = xname(name.prefix, name.local, ns.unwrap_or(""));
        self.attrs.push((name, v));
        Some(())
    }

    fn tag_done(&mut self, _: (), empty: bool) -> Option<()> {
        self.depth += 1;
        let meta = self.meta(self.tag_at, self.depth);
        let (prefix, local) = self.tag;
        let name = xname(prefix, local, self.tag_uri);
        self.send(&Event::StartElement(name), &meta)?;
        let decls = core::mem::take(&mut self.decls);
        let attrs = core::mem::take(&mut self.attrs);
        let vals = core::mem::take(&mut self.vals);
        let sent = (|| {
            for &(p, uri) in &decls {
                let local_element_ns = p == prefix && uri == self.tag_uri;
                let d = NsDecl { prefix: p, uri, local_element_ns };
                self.send(&Event::Namespace(d), &meta)?;
            }
            for &(n, v) in &attrs {
                let v = match v {
                    Val::In(v) => v,
                    Val::Own(a, b) => &vals[a..b],
                };
                self.send(&Event::Attribute(n, Value::Str(v)), &meta)?;
            }
            Some(())
        })();
        self.events += 1 + (decls.len() + attrs.len()) as u64;
        (self.decls, self.attrs, self.vals) = (decls, attrs, vals);
        sent?;
        if empty {
            // As `XmlReader`: the end shares the start's position.
            self.depth -= 1;
            let meta = EventMeta { depth: self.depth, ..meta };
            self.send(&Event::EndElement(name), &meta)?;
            self.events += 1;
        } else {
            self.open.push(name);
        }
        Some(())
    }

    fn text(&mut self, _: (), text: &str, at: usize) -> Option<()> {
        self.one(&Event::Characters(Value::Str(text)), at, self.depth)
    }

    fn end(&mut self, _: (), at: usize) -> Option<()> {
        let name = self.open.pop()?;
        self.depth -= 1;
        self.one(&Event::EndElement(name), at, self.depth)
    }

    fn comment(&mut self, _: Option<()>, text: &str, at: usize) -> Option<()> {
        self.one(&Event::Comment(text), at, self.depth)
    }

    fn pi(
        &mut self,
        _: Option<()>,
        target: &str,
        data: &str,
        at: usize,
    ) -> Option<()> {
        self.one(
            &Event::ProcessingInstruction { target, data },
            at,
            self.depth,
        )
    }
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use alloc::string::ToString;
    use alloc::vec::Vec;

    use crate::event::{EventMeta, OwnedEvent};
    use crate::grammar::GrammarSet;
    use crate::strings::{GlobalConfig, GlobalStrings};
    use crate::xml::{XmlConfig, XmlReader};
    use crate::{ErrorKind, Position, Step};

    /// The events, the error, and `position()` after the last event.
    type Run = (
        Vec<(OwnedEvent, EventMeta)>,
        Option<(ErrorKind, Position)>,
        Position,
    );

    /// The events of `xml` from `visit`, which reads whole documents
    /// here, or from `next`, which never does.
    fn run(xml: &[u8], cfg: XmlConfig, pull: bool) -> Run {
        let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
        let set = GrammarSet::schemaless();
        let g = set.attach(&strings).unwrap();
        let mut r: XmlReader = XmlReader::from_slice(cfg, &g, xml);
        let mut out = Vec::new();
        let result = if pull {
            loop {
                match r.next() {
                    Ok(Step::Event(e, m)) => out.push((e.to_owned(), m)),
                    Ok(_) => break Ok(()),
                    Err(e) => break Err(e),
                }
            }
        } else {
            r.visit(|e, m| {
                out.push((e.to_owned(), *m));
                Ok(())
            })
            .map(|_| ())
        };
        let error = result.err().map(|e| (e.kind(), e.position()));
        (out, error, r.position())
    }

    /// Whether this module reads `xml` without leaving it to
    /// `XmlReader`.
    fn whole(xml: &[u8]) -> bool {
        let Some(s) = super::text(xml, &crate::Limits::new()) else {
            return false;
        };
        let opts = super::Options {
            ignore_blanks: false,
            comments: true,
            pis: true,
            split_text: true,
            limits: crate::Limits::new(),
        };
        let mut t = super::Events::new(&s, 0, |_: &_, _: &_| Ok(()));
        t.read(opts).is_some()
    }

    fn same(name: &str, xml: &[u8]) {
        for cfg in [
            XmlConfig::new(),
            XmlConfig::new().report_comments(false).report_pis(false),
            XmlConfig::new().report_doctype(true),
        ] {
            let (pull, visit) =
                (run(xml, cfg.clone(), true), run(xml, cfg, false));
            if pull != visit {
                let at = pull.0.iter().zip(&visit.0).position(|(a, b)| a != b);
                panic!(
                    "{name}: first difference at event {at:?}\n\
                     pull:  {:?}\nvisit: {:?}\nends: {:?} {:?}",
                    at.map(|i| &pull.0[i]).or(pull.0.get(visit.0.len())),
                    at.map(|i| &visit.0[i]).or(visit.0.get(pull.0.len())),
                    pull.2,
                    visit.2,
                );
            }
        }
    }

    /// A document longer than one token is not borrowed by
    /// `from_slice`, but is still read here. Only `byte` differs: here
    /// it is the whole input, there the input read so far.
    #[test]
    fn long_documents_match_except_byte() {
        let mut xml = alloc::string::String::from("<r xmlns:p='urn:p'>");
        for i in 0..4000 {
            xml += &alloc::format!(
                "<p:e a='{i}' b='x&amp;y'>t\u{e9}xt {i}</p:e>\n"
            );
        }
        xml += "</r>";
        let limits = crate::Limits::new()
            .max_value_chars(1000)
            .max_expanded_bytes(1000);
        assert!(xml.len() > 4 * 1000 + 1000 + (1 << 16));
        assert!(whole(xml.as_bytes()));
        let cfg = XmlConfig::new().limits(limits);
        let (mut pull, mut visit) = (
            run(xml.as_bytes(), cfg.clone(), true),
            run(xml.as_bytes(), cfg, false),
        );
        for (_, m) in pull.0.iter_mut().chain(visit.0.iter_mut()) {
            m.position.byte = 0;
        }
        assert_eq!(pull.0.len(), visit.0.len());
        assert_eq!(pull.2, visit.2);
        assert_eq!(visit.2.byte, xml.len() as u64);
        assert!(pull == visit);
    }

    /// Rebinding one prefix to many URIs adds a local name per URI to
    /// the session, so the names budget counts URIs too: the document
    /// is left to `XmlReader`, which stops at `max_names` exactly.
    #[test]
    fn rebound_prefixes_stay_within_max_names() {
        let mut xml = alloc::string::String::from("<r>");
        for i in 0..33000 {
            xml += &alloc::format!("<p:x xmlns:p='urn:{i}'/>");
        }
        xml += "</r>";
        assert!(!whole(xml.as_bytes()));
        let (pull, visit) = (
            run(xml.as_bytes(), XmlConfig::new(), true),
            run(xml.as_bytes(), XmlConfig::new(), false),
        );
        assert_eq!(pull.1.map(|e| e.0), Some(ErrorKind::Limit));
        assert!(pull == visit);
    }

    /// A callback error poisons the reader: visiting again sends
    /// nothing and fails.
    #[test]
    fn visit_after_a_callback_error_fails() {
        let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
        let set = GrammarSet::schemaless();
        let g = set.attach(&strings).unwrap();
        let xml = b"<root>\n<a/>\n</root>";
        let mut r: XmlReader =
            XmlReader::from_slice(XmlConfig::new(), &g, xml);
        let stop = |_: &crate::Event<'_>, _: &EventMeta| {
            Err(crate::Error::new(ErrorKind::Arg, "stop"))
        };
        assert_eq!(r.visit(stop).unwrap_err().kind(), ErrorKind::Arg);
        let mut calls = 0;
        let again = r.visit(|_, _| {
            calls += 1;
            Ok(())
        });
        assert_eq!((again.unwrap_err().kind(), calls), (ErrorKind::State, 0));
    }

    #[test]
    fn events_match_the_streaming_reader() {
        let cases: &[&str] = &[
            "<a/>",
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<a>x</a>\n",
            "<a>one<!-- c -->two<?p d?>three</a>",
            "<!-- before --><?p before?>\n<a/><!-- after -->",
            "<a>x &amp; y &#x41;<![CDATA[<z>]]>]</a>",
            "<a>&lt;</a>",
            "<a><![CDATA[]]>x</a>",
            "<a xmlns='urn:a' xmlns:p='urn:p' p:x='1' y='2'><p:b/><c xmlns=''/></a>",
            "<p:a xmlns:p='urn:p'><p:a/></p:a>",
            "<a xml:lang='en' b='x&#10;y' c='a\tb'>t</a>",
            "<a>\n  <b>\u{e9}t\u{e9}</b>\n  <c d='\u{1F600}'/>\n</a>",
            "<a xmlns='a&amp;b'/>",
            "<a b='1' b='2'/>",
            "<a><b></a>",
            "<a>&undeclared;</a>",
            "<a>x</a><b/>",
            "<a>]]></a>",
            "<a/>trailing",
            "<a><\u{e9}l\u{e9}ment/><b c='1'/></a>",
            "<!DOCTYPE a [<!ENTITY e 'v'>]><a>&e;</a>",
            "\u{feff}<a/>",
            "<a>\r\n</a>",
        ];
        for (i, c) in cases.iter().enumerate() {
            same(&alloc::format!("case {i}"), c.as_bytes());
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files = Vec::new();
        let mut dirs = alloc::vec![root.join("fixtures")];
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    // EXI encodings, named with their options.
                    if !p.ends_with("encodings") {
                        dirs.push(p);
                    }
                } else if p
                    .extension()
                    .is_some_and(|x| x == "xml" || x == "svg" || x == "xsd")
                {
                    files.push(p);
                }
            }
        }
        assert!(files.len() > 50);
        let mut read_here = 0;
        for p in &files {
            let xml = std::fs::read(p).unwrap();
            same(&p.display().to_string(), &xml);
            read_here += usize::from(whole(&xml));
        }
        // Most documents are read here, so the comparison means
        // something.
        assert!(read_here * 2 > files.len(), "{read_here} of {}", files.len());
    }
}
