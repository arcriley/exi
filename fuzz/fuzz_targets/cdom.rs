//! The C DOM, used as a C program uses it: a document read from XML
//! text, then calls chosen by the input that make, move, copy, change
//! and free nodes, attributes and namespaces. Each call keeps to its
//! contract; the sanitizer finds memory misuse inside them. At the end
//! the document's XML text reads back to the same text.
#![no_main]

use core::ffi::{c_char, c_int};
use core::ptr::{null, null_mut};
use exi::capi::dom::*;
use exi::capi::*;
use exi::dom::raw::*;
use libfuzzer_sys::fuzz_target;
use std::ffi::CString;

/// Names, among them some that are not names, prefixed ones and the
/// reserved `xml` and `xmlns`.
const NAMES: &[&str] = &[
    "a", "b", "c", "x:a", "y:b", "x:c", "xml:lang", "xmlns", "xmlns:x", "1",
    "", "a b",
];
const TEXTS: &[&str] =
    &["", "text", " ", "a&b<c>\"'", "]]>", "\r\n\t", "é😀", "--", "?>"];
const HREFS: &[&str] =
    &["urn:x", "urn:y", "", "http://www.w3.org/XML/1998/namespace"];
const PREFIXES: &[&str] = &["x", "y", "xml", "xmlns", ""];

/// More nodes than this and copies stop: each can double the document.
const MAX_NODES: usize = 4000;
/// Text a node may hold and still be copied: a copy merged into the
/// text it came from doubles it, so copies alone grow text without
/// bound.
const MAX_COPY_TEXT: usize = 1 << 16;

struct Input<'a>(&'a [u8]);

impl Input<'_> {
    fn byte(&mut self) -> Option<u8> {
        let (&b, rest) = self.0.split_first()?;
        self.0 = rest;
        Some(b)
    }
    fn byte0(&mut self) -> u8 {
        self.byte().unwrap_or(0)
    }
    fn pick<T: Copy>(&mut self, v: &[T]) -> Option<T> {
        let b = self.byte0() as usize;
        (!v.is_empty()).then(|| v[b % v.len()])
    }
    /// A word from `words`, or up to seven bytes of the input.
    fn text(&mut self, words: &[&str]) -> CString {
        let b = self.byte0();
        if b < 0xc0 {
            return CString::new(words[b as usize % words.len()]).unwrap();
        }
        let n = ((b & 7) as usize).min(self.0.len());
        let (s, rest) = self.0.split_at(n);
        self.0 = rest;
        CString::new(s.iter().copied().filter(|&c| c != 0).collect::<Vec<_>>())
            .unwrap()
    }
}

/// The nodes a program can reach now.
#[derive(Default)]
struct Live {
    elems: Vec<exiNodePtr>,
    /// Elements, text, comments, PIs and references.
    nodes: Vec<exiNodePtr>,
    attrs: Vec<exiAttrPtr>,
}

impl Live {
    /// Everything reachable from the documents and the unlinked
    /// nodes the program holds.
    unsafe fn walk(
        docs: &[exiDocPtr],
        free: &[exiNodePtr],
        attrs: &[exiAttrPtr],
    ) -> Self {
        let mut live = Live::default();
        let mut todo: Vec<exiNodePtr> = Vec::new();
        unsafe {
            for &d in docs {
                todo.push((*d).children);
            }
            todo.extend_from_slice(free);
            for &a in attrs {
                live.attrs.push(a);
                todo.push((*a).children);
            }
            let mut seen = 0usize;
            while let Some(mut n) = todo.pop() {
                while !n.is_null() {
                    seen += 1;
                    assert!(seen < 1 << 20, "a cycle in the tree");
                    match (*n).r#type {
                        EXI_ELEMENT_NODE => {
                            live.elems.push(n);
                            live.nodes.push(n);
                            todo.push((*n).children);
                            let mut a = (*n).properties;
                            while !a.is_null() {
                                live.attrs.push(a);
                                todo.push((*a).children);
                                a = (*a).next;
                            }
                        }
                        EXI_DTD_NODE => {}
                        EXI_ENTITY_REF_NODE => live.nodes.push(n),
                        _ => {
                            live.nodes.push(n);
                            todo.push((*n).children);
                        }
                    }
                    n = (*n).next;
                }
            }
        }
        live
    }
}

/// The unlinked nodes the program holds: the first of each list.
/// `held` may name nodes since linked again, or no longer first.
unsafe fn heads(held: &[exiNodePtr]) -> Vec<exiNodePtr> {
    let mut out = Vec::new();
    for &n in held {
        unsafe {
            if !(*n).parent.is_null() {
                continue;
            }
            let mut h = n;
            while !(*h).prev.is_null() {
                h = (*h).prev;
            }
            if !out.contains(&h) {
                out.push(h);
            }
        }
    }
    out
}

/// A node and the ones after it.
unsafe fn list(mut n: exiNodePtr) -> Vec<exiNodePtr> {
    let mut out = Vec::new();
    while !n.is_null() {
        out.push(n);
        n = unsafe { (*n).next };
    }
    out
}

/// A node for a trace: its address, kind and name.
unsafe fn show(n: exiNodePtr) -> String {
    unsafe {
        let name = if (*n).name.is_null() {
            String::new()
        } else {
            std::ffi::CStr::from_ptr((*n).name.cast())
                .to_string_lossy()
                .into_owned()
        };
        format!("{:x}:{}:{name}", n as usize & 0xffff, (*n).r#type)
    }
}

unsafe fn cstr(p: *const u8) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe {
        std::ffi::CStr::from_ptr(p.cast()).to_string_lossy().into_owned()
    }
}

unsafe fn href(ns: *const RawNs) -> String {
    if ns.is_null() { String::new() } else { unsafe { cstr((*ns).href) } }
}

/// What XML text can tell apart: names with their namespaces, sorted
/// attributes, text joined and never empty, comments and PIs.
unsafe fn shape(mut n: exiNodePtr) -> Vec<String> {
    let mut out = Vec::new();
    let mut text = String::new();
    unsafe {
        while !n.is_null() {
            match (*n).r#type {
                EXI_TEXT_NODE | EXI_CDATA_SECTION_NODE => {
                    let c = exiNodeGetContent(n);
                    text.push_str(&cstr(c));
                    free_text(c);
                }
                kind => {
                    if !text.is_empty() {
                        out.push(format!(
                            "text {}",
                            core::mem::take(&mut text)
                        ));
                    }
                    match kind {
                        EXI_ELEMENT_NODE => {
                            out.push(format!(
                                "<{{{}}}{}",
                                href((*n).ns),
                                cstr((*n).name)
                            ));
                            let mut attrs = Vec::new();
                            let mut a = (*n).properties;
                            while !a.is_null() {
                                let v = exiNodeGetContent(a.cast());
                                attrs.push(format!(
                                    "@{{{}}}{}={}",
                                    href((*a).ns),
                                    cstr((*a).name),
                                    cstr(v)
                                ));
                                free_text(v);
                                a = (*a).next;
                            }
                            attrs.sort();
                            out.extend(attrs);
                            out.extend(shape((*n).children));
                            out.push(">".into());
                        }
                        EXI_DTD_NODE => out.push("dtd".into()),
                        _ => out.push(format!(
                            "{kind} {} {}",
                            cstr((*n).name),
                            as_read(kind, &cstr((*n).content))
                        )),
                    }
                }
            }
            n = (*n).next;
        }
    }
    if !text.is_empty() {
        out.push(format!("text {text}"));
    }
    out
}

/// Comment or PI content as XML text reads it back: line ends become
/// LF (XML 2.11), and PI data loses the white space that parts it from
/// the target (XML 2.6). Neither can be escaped.
fn as_read(kind: c_int, s: &str) -> String {
    let s = s.replace("\r\n", "\n").replace('\r', "\n");
    match kind {
        EXI_PI_NODE => s.trim_start_matches([' ', '\t', '\n']).into(),
        _ => s,
    }
}

/// A length up to that of `t`: `…Len` calls read only that far.
fn len(inp: &mut Input<'_>, t: &CString) -> c_int {
    (inp.byte0() as usize % (t.as_bytes().len() + 1)) as c_int
}

unsafe fn dump(d: exiDocPtr) -> Vec<u8> {
    let (mut mem, mut size) = (null_mut(), 0);
    unsafe {
        exiDocDumpMemory(d, &mut mem, &mut size);
        if mem.is_null() {
            return Vec::new();
        }
        let out = std::slice::from_raw_parts(mem, size as usize).to_vec();
        exiFree(mem.cast());
        out
    }
}

unsafe fn free_text(p: *mut exiChar) {
    unsafe { exiFree(p.cast()) };
}

/// The document as EXI, written and read back.
unsafe fn through_exi(d: exiDocPtr, preserve: u32) {
    unsafe {
        let mut o = core::mem::zeroed::<exi_options>();
        exi_options_init(&mut o);
        o.coding = EXI_CODING_BYTE_ALIGNED;
        o.preserve = preserve;
        let mut cfg = core::mem::zeroed::<exi_writer_config>();
        cfg.size = core::mem::size_of::<exi_writer_config>() as u32;
        cfg.options = &o;
        let w = exi_writer_new(&cfg);
        if w.is_null() {
            return;
        }
        if exiDocWriteTo(d, w) == EXI_OK {
            let (mut p, mut n) = (null(), 0);
            if exi_writer_take(w, &mut p, &mut n) == EXI_OK {
                let mut rc = core::mem::zeroed::<exi_reader_config>();
                rc.size = core::mem::size_of::<exi_reader_config>() as u32;
                rc.format = EXI_FORMAT_EXI;
                let r = exi_reader_new(&rc);
                exi_reader_feed(r, p.cast(), n, EXI_FEED_FINAL, null_mut());
                let back = exiDocReadFrom(r, null_mut());
                exiFreeDoc(back);
                exi_reader_free(r);
            }
        }
        exi_writer_free(w);
    }
}

fuzz_target!(|data: &[u8]| {
    // XML text up to the first NUL, then the calls.
    let cut = data.iter().position(|&b| b == 0).unwrap_or(data.len());
    let (xml, ops) = data.split_at(cut);
    let mut inp = Input(ops.get(1..).unwrap_or(&[]));
    unsafe {
        let mut doc = exiReadMemory(
            xml.as_ptr().cast::<c_char>(),
            xml.len() as c_int,
            null(),
            null(),
            0,
        );
        if doc.is_null() {
            doc = exiNewDoc(c"1.0".as_ptr().cast());
        }
        let other = exiNewDoc(c"1.0".as_ptr().cast());
        let docs = [doc, other];
        // Unlinked nodes and attributes the program owns.
        let mut held: Vec<exiNodePtr> = Vec::new();
        let mut held_attrs: Vec<exiAttrPtr> = Vec::new();

        // CDOM_TRACE=1 prints each call when replaying an input.
        let trace = std::env::var_os("CDOM_TRACE").is_some();
        for _ in 0..256 {
            let Some(op) = inp.byte() else { break };
            let live = Live::walk(&docs, &held, &held_attrs);
            // Every node of the held lists: a call can split a list.
            let mut all: Vec<exiNodePtr> =
                held.iter().flat_map(|&h| list(h)).collect();
            let mut gone: Vec<exiNodePtr> = Vec::new();
            let d = docs[(op >> 7) as usize];
            let elem = inp.pick(&live.elems);
            let node = inp.pick(&live.nodes);
            let attr = inp.pick(&live.attrs);
            let root = inp.pick(&held);
            // A node to place: one held, or one in a tree (moved).
            let mover =
                if inp.byte0() & 1 == 0 { root.or(node) } else { node };
            if trace {
                eprintln!(
                    "op {} doc {} elem {:?} node {:?} attr {:?} root {:?} mover {:?} held {:?}",
                    op & 0x7f,
                    op >> 7,
                    elem.map(|n| show(n)),
                    node.map(|n| show(n)),
                    attr.map(|a| show(a.cast())),
                    root.map(|n| show(n)),
                    mover.map(|n| show(n)),
                    held.iter().map(|&n| show(n)).collect::<Vec<_>>(),
                );
            }
            match op & 0x7f {
                0 => {
                    let Some(p) = elem else { continue };
                    let name = inp.text(NAMES);
                    let content = inp.text(TEXTS);
                    let ns = if inp.byte0() & 1 == 0 {
                        null_mut()
                    } else {
                        let prefix = inp.text(PREFIXES);
                        exiSearchNs((*p).doc, p, prefix.as_ptr().cast())
                    };
                    let c = if op & 0x80 == 0 {
                        exiNewChild
                    } else {
                        exiNewTextChild
                    };
                    c(p, ns, name.as_ptr().cast(), content.as_ptr().cast());
                }
                1 => {
                    let t = inp.text(TEXTS);
                    let s = t.as_ptr().cast();
                    let n = match inp.byte0() % 9 {
                        0 => exiNewDocText(d, s),
                        1 => exiNewDocTextLen(d, s, len(&mut inp, &t)),
                        2 => exiNewDocComment(d, s),
                        3 => {
                            exiNewDocPI(d, inp.text(NAMES).as_ptr().cast(), s)
                        }
                        4 => {
                            exiNewReference(d, inp.text(NAMES).as_ptr().cast())
                        }
                        5 => exiNewText(s),
                        6 => exiNewComment(s),
                        7 => exiNewPI(inp.text(NAMES).as_ptr().cast(), s),
                        _ => exiNewNode(
                            null_mut(),
                            inp.text(NAMES).as_ptr().cast(),
                        ),
                    };
                    if !n.is_null() {
                        all.push(n);
                    }
                }
                2 => {
                    let name = inp.text(NAMES);
                    let content = inp.text(TEXTS);
                    let n = exiNewDocNode(
                        d,
                        null_mut(),
                        name.as_ptr().cast(),
                        if inp.byte0() & 1 == 0 {
                            null()
                        } else {
                            content.as_ptr().cast()
                        },
                    );
                    if !n.is_null() {
                        all.push(n);
                    }
                }
                3 => {
                    // Text into text merges, and frees what was added.
                    let Some(p) = (if op & 0x80 == 0 { elem } else { node })
                    else {
                        continue;
                    };
                    let Some(c) = mover else { continue };
                    let r = exiAddChild(p, c);
                    if !r.is_null() && r != c {
                        gone.push(c);
                    }
                }
                4 => {
                    let (Some(at), Some(c)) = (node, mover) else { continue };
                    let f = match inp.byte0() % 3 {
                        0 => exiAddNextSibling,
                        1 => exiAddPrevSibling,
                        _ => exiAddSibling,
                    };
                    let r = f(at, c);
                    if !r.is_null() && r != c {
                        gone.push(c);
                    }
                }
                5 => {
                    let Some(n) = node else { continue };
                    exiUnlinkNode(n);
                    all.push(n);
                }
                6 => {
                    let Some(n) = mover else { continue };
                    if op & 0x80 == 0 {
                        gone.push(n);
                        exiFreeNode(n);
                    } else {
                        gone.extend(list(n));
                        exiFreeNodeList(n);
                    }
                }
                7 => {
                    let Some(old) = node else { continue };
                    if (*old).parent.is_null() {
                        continue;
                    }
                    let cur = if inp.byte0() & 1 == 0 {
                        root.unwrap_or(null_mut())
                    } else {
                        null_mut()
                    };
                    let r = exiReplaceNode(old, cur);
                    if !r.is_null() {
                        all.push(r);
                    }
                }
                8 => {
                    let Some(n) = node else { continue };
                    if live.nodes.len() + live.attrs.len() > MAX_NODES {
                        continue;
                    }
                    let t = exiNodeGetContent(n);
                    let big = cstr(t).len() > MAX_COPY_TEXT;
                    free_text(t);
                    if big {
                        continue;
                    }
                    let ext = inp.byte0() as c_int % 3;
                    let c = if op & 0x80 == 0 {
                        exiCopyNode(n, ext)
                    } else {
                        exiDocCopyNode(n, docs[inp.byte0() as usize & 1], ext)
                    };
                    if !c.is_null() {
                        all.push(c);
                    }
                }
                9 => {
                    let n = match (inp.byte0() & 1, attr) {
                        (0, Some(a)) => a.cast(),
                        _ => {
                            let Some(n) = node else { continue };
                            n
                        }
                    };
                    let t = inp.text(TEXTS);
                    let s = t.as_ptr().cast();
                    match inp.byte0() % 5 {
                        0 => {
                            exiNodeSetContent(n, s);
                        }
                        1 => {
                            exiNodeSetContentLen(n, s, len(&mut inp, &t));
                        }
                        2 => {
                            exiNodeAddContent(n, s);
                        }
                        3 => {
                            exiNodeAddContentLen(n, s, len(&mut inp, &t));
                        }
                        _ => {
                            exiNodeSetName(n, inp.text(NAMES).as_ptr().cast())
                        }
                    }
                }
                10 => {
                    let name = inp.text(NAMES);
                    let value = inp.text(TEXTS);
                    let (name, value) =
                        (name.as_ptr().cast(), value.as_ptr().cast());
                    match inp.byte0() % 6 {
                        0 => {
                            let Some(e) = elem else { continue };
                            exiSetProp(e, name, value);
                        }
                        1 => {
                            let Some(e) = elem else { continue };
                            exiNewProp(e, name, value);
                        }
                        2 => {
                            let a = exiNewProp(null_mut(), name, value);
                            if !a.is_null() {
                                held_attrs.push(a);
                            }
                        }
                        3 => {
                            let Some(e) = elem else { continue };
                            let prefix = inp.text(PREFIXES);
                            let ns = exiSearchNs(
                                (*e).doc,
                                e,
                                prefix.as_ptr().cast(),
                            );
                            exiSetNsProp(e, ns, name, value);
                        }
                        4 => {
                            let Some(e) = elem else { continue };
                            exiUnsetProp(e, name);
                        }
                        _ => {
                            let Some(e) = elem else { continue };
                            let prefix = inp.text(PREFIXES);
                            let ns = exiSearchNs(
                                (*e).doc,
                                e,
                                prefix.as_ptr().cast(),
                            );
                            exiUnsetNsProp(e, ns, name);
                        }
                    }
                }
                11 => {
                    let Some(a) = attr else { continue };
                    held_attrs.retain(|&h| h != a);
                    if op & 0x80 == 0 {
                        exiRemoveProp(a);
                    } else {
                        exiFreeProp(a);
                    }
                }
                12 => {
                    // An attribute held goes onto an element.
                    let (Some(e), Some(a)) = (elem, inp.pick(&held_attrs))
                    else {
                        continue;
                    };
                    if !exiAddChild(e, a.cast()).is_null() {
                        held_attrs.retain(|&h| h != a);
                    }
                }
                13 => {
                    let Some(e) = elem else { continue };
                    let href = inp.text(HREFS);
                    let prefix = inp.text(PREFIXES);
                    let prefix = if inp.byte0() & 1 == 0 {
                        prefix.as_ptr().cast()
                    } else {
                        null()
                    };
                    exiNewNs(e, href.as_ptr().cast(), prefix);
                }
                14 => {
                    // A namespace in scope where it is used.
                    let prefix = inp.text(PREFIXES);
                    let prefix = if inp.byte0() & 1 == 0 {
                        prefix.as_ptr().cast()
                    } else {
                        null()
                    };
                    match (inp.byte0() & 1, attr) {
                        (0, Some(a)) if !(*a).parent.is_null() => {
                            let p = (*a).parent;
                            exiSetNs(
                                a.cast(),
                                exiSearchNs((*p).doc, p, prefix),
                            );
                        }
                        _ => {
                            let Some(e) = elem else { continue };
                            exiSetNs(e, exiSearchNs((*e).doc, e, prefix));
                        }
                    }
                }
                15 => {
                    let Some(e) = (if op & 0x80 == 0 { elem } else { root })
                    else {
                        continue;
                    };
                    let old = exiDocSetRootElement(
                        docs[inp.byte0() as usize & 1],
                        e,
                    );
                    if !old.is_null() {
                        all.push(old);
                    }
                }
                16 => {
                    let (Some(p), Some(r)) = (elem, root) else { continue };
                    exiAddChildList(p, r);
                }
                17 => {
                    // Reading changes nothing.
                    let n = node.unwrap_or(null_mut());
                    let e = elem.unwrap_or(null_mut());
                    free_text(exiNodeGetContent(n));
                    free_text(exiGetNodePath(n));
                    free_text(exiNodeListGetString(
                        d,
                        n,
                        inp.byte0() as c_int & 1,
                    ));
                    exiNodeIsText(n);
                    exiIsBlankNode(n);
                    exiGetLineNo(n);
                    let mut v = core::mem::zeroed::<exi_value>();
                    exiNodeGetValue(n, &mut v);
                    if let Some(a) = attr {
                        free_text(exiNodeGetContent(a.cast()));
                        exiNodeGetValue(a.cast(), &mut v);
                    }
                    let name = inp.text(NAMES);
                    let href = inp.text(HREFS);
                    let (name, href) =
                        (name.as_ptr().cast(), href.as_ptr().cast());
                    if !e.is_null() {
                        free_text(exiGetProp(e, name));
                        free_text(exiGetNoNsProp(e, name));
                        free_text(exiGetNsProp(e, name, href));
                        exiHasProp(e, name);
                        exiHasNsProp(e, name, href);
                        exiSearchNsByHref((*e).doc, e, href);
                        exiFree(exiGetNsList((*e).doc, e).cast());
                        exiFirstElementChild(e);
                        exiLastElementChild(e);
                        exiNextElementSibling(e);
                        exiPreviousElementSibling(e);
                        exiChildElementCount(e);
                        let (mut mem, mut size) = (null_mut(), 0);
                        exiNodeDumpMemory(e, &mut mem, &mut size);
                        free_text(mem);
                    }
                }
                18 => {
                    let copy = exiCopyDoc(d, inp.byte0() as c_int & 1);
                    dump(copy);
                    exiFreeDoc(copy);
                }
                19 => {
                    let p = EXI_PRESERVE_COMMENTS
                        | EXI_PRESERVE_PIS
                        | EXI_PRESERVE_PREFIXES;
                    through_exi(d, inp.byte0() as u32 & p);
                }
                _ => continue,
            }
            all.retain(|n| !gone.contains(n));
            held = heads(&all);
            held_attrs.retain(|&a| (*a).parent.is_null());
        }

        // XML text the document writes reads back to the same tree.
        let text = dump(doc);
        let again = exiReadMemory(
            text.as_ptr().cast(),
            text.len() as c_int,
            null(),
            null(),
            0,
        );
        if !again.is_null() {
            assert_eq!(
                shape((*again).children),
                shape((*doc).children),
                "{}",
                String::from_utf8_lossy(&text),
            );
            exiFreeDoc(again);
        }

        for n in heads(&held) {
            exiFreeNodeList(n);
        }
        for a in held_attrs {
            exiFreeProp(a);
        }
        exiFreeDoc(doc);
        exiFreeDoc(other);
    }
});
