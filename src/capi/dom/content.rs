// src/capi/dom/content.rs
//
// C DOM content and typed values
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use super::*;

/// `xmlNodeGetContent`: malloc'd text, typed values written as text.
///
/// # Safety
///
/// `n` is NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a>x<b>y</b><!--not text-->z</a>"));
///     assert_eq!(text(exiNodeGetContent(exiDocGetRootElement(d))), "xyz");
///     assert!(exiNodeGetContent(null()).is_null());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNodeGetContent(n: *const RawNode) -> *mut exiChar {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        let Some((d, id)) = (unsafe { node(n as *const RawCommon) }) else {
            return ptr::null_mut();
        };
        out_str(&d.content(id))
    })
}

/// `s` is the content, or `None` for none (NULL content clears it).
/// Content that is not UTF-8 has to be refused by the caller.
fn set_content(n: exiNodePtr, s: Option<&str>) -> c_int {
    guard(-1, || {
        // SAFETY: a live node from the caller.
        let Some((mut d, id)) = (unsafe { node(n as *const RawCommon) })
        else {
            return -1;
        };
        if d.set_content(id, s.unwrap_or("")).is_ok() { 0 } else { -1 }
    })
}

/// `xmlNodeSetContent`: 0, or -1.
///
/// # Safety
///
/// `n` is live; `content` NULL or NUL-terminated.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a>old<b/></a>"));
///     let a = exiDocGetRootElement(d);
///     assert_eq!(exiNodeSetContent(a, s!("new")), 0);
///     assert_eq!(text(exiNodeGetContent(a)), "new");
///     assert_eq!(exiChildElementCount(a), 0);                      // children replaced
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNodeSetContent(
    n: exiNodePtr,
    content: *const exiChar,
) -> c_int {
    // SAFETY: the caller's contract.
    match unsafe { cs(content) } {
        None if !content.is_null() => -1,
        s => set_content(n, s),
    }
}

/// `xmlNodeSetContentLen`.
///
/// # Safety
///
/// `n` is live; `content` valid for `len` bytes.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a>old</a>"));
///     let a = exiDocGetRootElement(d);
///     assert_eq!(exiNodeSetContentLen(a, s!("newer"), 3), 0);
///     assert_eq!(text(exiNodeGetContent(a)), "new");
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNodeSetContentLen(
    n: exiNodePtr,
    content: *const exiChar,
    len: c_int,
) -> c_int {
    // SAFETY: the caller's contract.
    match unsafe { cs_len(content, len) } {
        None if !content.is_null() => -1,
        s => set_content(n, s),
    }
}

fn add_content(n: exiNodePtr, s: Option<&str>) -> c_int {
    guard(-1, || {
        // SAFETY: a live node from the caller.
        let (Some((mut d, id)), Some(s)) =
            (unsafe { node(n as *const RawCommon) }, s)
        else {
            return -1;
        };
        if d.add_content(id, s).is_ok() { 0 } else { -1 }
    })
}

/// `xmlNodeAddContent`.
///
/// # Safety
///
/// `n` is live; `content` NUL-terminated.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a>one</a>"));
///     let a = exiDocGetRootElement(d);
///     exiNodeAddContent(a, s!(", two"));
///     assert_eq!(text(exiNodeGetContent(a)), "one, two");
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNodeAddContent(
    n: exiNodePtr,
    content: *const exiChar,
) -> c_int {
    // SAFETY: the caller's contract.
    add_content(n, unsafe { cs(content) })
}

/// `xmlNodeAddContentLen`.
///
/// # Safety
///
/// `n` is live; `content` valid for `len` bytes.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a>one</a>"));
///     let a = exiDocGetRootElement(d);
///     exiNodeAddContentLen(a, s!("+2 more"), 2);
///     assert_eq!(text(exiNodeGetContent(a)), "one+2");
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNodeAddContentLen(
    n: exiNodePtr,
    content: *const exiChar,
    len: c_int,
) -> c_int {
    // SAFETY: the caller's contract.
    add_content(n, unsafe { cs_len(content, len) })
}

/// `xmlNodeListGetString`: the text of `list` and its following
/// siblings; entity references as `&name;` unless `inLine`. NULL for an
/// empty result.
///
/// # Safety
///
/// `list` is NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a>x</a>"));
///     let a = exiDocGetRootElement(d);
///     exiAddChild(a, exiNewReference(d, s!("e")));
///     exiAddChild(a, exiNewDocText(d, s!("y")));
///     assert_eq!(text(exiNodeListGetString(d, (*a).children, 0)), "x&e;y");
///     assert_eq!(text(exiNodeListGetString(d, (*a).children, 1)), "xy");
///     assert!(exiNodeListGetString(d, null(), 0).is_null());       // empty
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNodeListGetString(
    _d: exiDocPtr,
    list: *const RawNode,
    inLine: c_int,
) -> *mut exiChar {
    guard(ptr::null_mut(), || {
        let mut out = String::new();
        let mut c = list;
        while !c.is_null() {
            // SAFETY: walking the caller's live list.
            unsafe {
                if let Some((d, id)) = node(c as *const RawCommon) {
                    match d.kind(id) {
                        NodeKind::Text => out.push_str(&d.content(id)),
                        NodeKind::EntityReference if inLine == 0 => {
                            out.push('&');
                            out.push_str(d.node_name(id));
                            out.push(';');
                        }
                        _ => {}
                    }
                }
                c = (*c).next;
            }
        }
        if out.is_empty() { ptr::null_mut() } else { out_str(&out) }
    })
}

/// `xmlNodeIsText`.
///
/// # Safety
///
/// `n` is NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a>t</a>"));
///     let a = exiDocGetRootElement(d);
///     assert_eq!((exiNodeIsText((*a).children), exiNodeIsText(a), exiNodeIsText(null())), (1, 0, 0));
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNodeIsText(n: *const RawNode) -> c_int {
    // SAFETY: the caller's contract.
    (!n.is_null() && unsafe { (*n).r#type } == EXI_TEXT_NODE) as c_int
}

/// `xmlIsBlankNode`.
///
/// # Safety
///
/// `n` is NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a> <b/>x</a>"));
///     let a = exiDocGetRootElement(d);
///     let blank = (*a).children;
///     assert_eq!(exiIsBlankNode(blank), 1);
///     assert_eq!(exiIsBlankNode((*a).last), 0);                    // "x"
///     assert_eq!(exiIsBlankNode(a), 0);
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiIsBlankNode(n: *const RawNode) -> c_int {
    guard(0, || {
        // SAFETY: the caller's contract.
        unsafe { node(n as *const RawCommon) }
            .is_some_and(|(d, id)| d.is_blank(id)) as c_int
    })
}

/// `xmlNodeSetName`.
///
/// # Safety
///
/// `n` is live; `name` NUL-terminated.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<x:a xmlns:x='urn:x'/>"));
///     let a = exiDocGetRootElement(d);
///     let ns = (*a).ns;
///     exiNodeSetName(a, s!("z"));
///     assert_eq!(name(a), "z");
///     assert_eq!((*a).ns, ns);                                     // the namespace stays
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNodeSetName(n: exiNodePtr, name: *const exiChar) {
    guard((), || {
        // SAFETY: the caller's contract.
        let (Some((mut d, id)), Some(local)) =
            (unsafe { node(n as *const RawCommon) }, unsafe { cs(name) })
        else {
            return;
        };
        let (uri, prefix) = match d.name(id) {
            Some(nm) => {
                (nm.uri().to_string(), nm.prefix().map(str::to_string))
            }
            None => (String::new(), None),
        };
        let mut nm = Name::new(&uri, local);
        if let Some(p) = &prefix {
            nm = nm.with_prefix(p);
        }
        let _ = d.rename(id, nm);
    })
}

/// `xmlGetLineNo`: the line of a node read from XML text, or -1.
///
/// # Safety
///
/// `n` is NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a>\n\n<b/></a>"));
///     let a = exiDocGetRootElement(d);
///     assert_eq!(exiGetLineNo(a), 1);
///     assert_eq!(exiGetLineNo((*a).last), 3);
///     assert_eq!(exiGetLineNo(exiNewDocNode(d, null_mut(), s!("new"), null())), -1);
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiGetLineNo(n: *const RawNode) -> c_long {
    // SAFETY: the caller's contract.
    match unsafe { n.as_ref() } {
        Some(n) if n.line != 0 => c_long::from(n.line),
        _ => -1,
    }
}

/// `xmlGetNodePath`: malloc'd.
///
/// # Safety
///
/// `n` is NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<r><a/><a/></r>"));
///     let r = exiDocGetRootElement(d);
///     assert_eq!(text(exiGetNodePath(r)), "/r");
///     assert_eq!(text(exiGetNodePath((*r).last)), "/r/a[2]");
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiGetNodePath(n: *const RawNode) -> *mut exiChar {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        let Some((d, id)) = (unsafe { node(n as *const RawCommon) }) else {
            return ptr::null_mut();
        };
        out_str(&d.path(id))
    })
}

/// A text node's or attribute's value, typed as it came: `out` is valid
/// until the next `exiNodeGetValue` on the same document or a change to
/// the node. `EXI_E_ARG` for other nodes.
///
/// # Safety
///
/// `n` is live; `out` points to an `exi_value`.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     use exi::capi::{EXI_E_ARG, EXI_OK, EXI_V_STRING, exi_value};
///     let d = exiParseDoc(s!("<a>5</a>"));
///     let a = exiDocGetRootElement(d);
///     let mut v = core::mem::zeroed::<exi_value>();
///     assert_eq!(exiNodeGetValue((*a).children, &mut v), EXI_OK);
///     assert_eq!(v.r#type, EXI_V_STRING);                          // schema-less: text
///     assert_eq!(core::slice::from_raw_parts(v.text.ptr.cast::<u8>(), v.text.len), b"5");
///     assert_eq!(exiNodeGetValue(a, &mut v), EXI_E_ARG);           // not a text node
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNodeGetValue(
    n: *const RawNode,
    out: *mut exi_value,
) -> exi_status {
    guard(EXI_E_INTERNAL, || {
        // SAFETY: the caller's contract.
        let Some((mut d, id)) = (unsafe { node(n as *const RawCommon) })
        else {
            return EXI_E_ARG;
        };
        if out.is_null() {
            return EXI_E_ARG;
        }
        let mut sc = match d
            .scratch()
            .take()
            .and_then(|b| b.downcast::<Scratch>().ok())
        {
            Some(s) => s,
            None => Box::new(Scratch::default()),
        };
        sc.clear();
        let r = match d.value(id) {
            Some(v) => {
                let c = sc.value(v, false);
                // SAFETY: the caller's pointer.
                unsafe { *out = c };
                EXI_OK
            }
            None => EXI_E_ARG,
        };
        *d.scratch() = Some(sc);
        r
    })
}

/// Sets a text node's, attribute's or element's content to a typed
/// value.
///
/// # Safety
///
/// `n` is live; `v` points to a filled `exi_value`.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     use exi::capi::{EXI_OK, EXI_V_INT, exi_value};
///     let d = exiParseDoc(s!("<a>old</a>"));
///     let a = exiDocGetRootElement(d);
///     let mut v = core::mem::zeroed::<exi_value>();
///     v.r#type = EXI_V_INT;
///     v.u.integer = -42;
///     assert_eq!(exiNodeSetValue((*a).children, &v), EXI_OK);
///     assert_eq!(text(exiNodeGetContent(a)), "-42");
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNodeSetValue(
    n: exiNodePtr,
    v: *const exi_value,
) -> exi_status {
    guard(EXI_E_INTERNAL, || {
        // SAFETY: the caller's contract.
        let Some((mut d, id)) = (unsafe { node(n as *const RawCommon) })
        else {
            return EXI_E_ARG;
        };
        // SAFETY: as above.
        let Some(v) = (unsafe { v.as_ref().and_then(|v| value_from(v)) })
        else {
            return EXI_E_ARG;
        };
        if d.set_content_value(id, v).is_ok() { EXI_OK } else { EXI_E_ARG }
    })
}
