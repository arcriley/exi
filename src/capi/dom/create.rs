// src/capi/dom/create.rs
//
// Creating C DOM nodes
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use super::*;

fn element_in(
    d: &mut Document<'_>,
    uri: &str,
    prefix: Option<&str>,
    local: &str,
    content: Option<&str>,
) -> Result<NodeId> {
    let mut name = Name::new(uri, local);
    if let Some(p) = prefix {
        name = name.with_prefix(p);
    }
    let e = d.new_element(name)?;
    if let Some(t) = content {
        let t = d.new_text(t);
        d.append_child(e, t)?;
    }
    Ok(e)
}

/// `xmlNewDocNode`: an element in `ns` (NULL: no namespace), with
/// `content` as text.
///
/// # Safety
///
/// `d` is live; `ns` NULL or live; strings NUL-terminated.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiNewDoc(s!("1.0"));
///     let r = exiNewDocNode(d, null_mut(), s!("r"), null());
///     exiDocSetRootElement(d, r);
///     let ns = exiNewNs(r, s!("urn:x"), s!("x"));
///     let e = exiNewDocNode(d, ns, s!("e"), s!("some text"));
///     exiAddChild(r, e);
///     assert_eq!((*e).ns, ns);
///     assert_eq!(text(exiNodeGetContent(e)), "some text");
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNewDocNode(
    d: exiDocPtr,
    ns: exiNsPtr,
    name: *const exiChar,
    content: *const exiChar,
) -> exiNodePtr {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        unsafe {
            let (Some(mut d), Some(local), Some(content)) =
                (doc(d), cs(name), cs_opt(content))
            else {
                return ptr::null_mut();
            };
            let (uri, prefix) = ns_name(ns);
            match element_in(&mut d, uri, prefix, local, content) {
                Ok(e) => d.raw(e) as exiNodePtr,
                Err(_) => ptr::null_mut(),
            }
        }
    })
}

/// `xmlNewNode`: an element with no document yet (see "Where libexi
/// differs" in the module documentation).
///
/// # Safety
///
/// As `exiNewDocNode`.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let n = exiNewNode(null_mut(), s!("a"));                     // no document yet
///     let d = exiNewDoc(s!("1.0"));
///     exiDocSetRootElement(d, n);                                  // moved, same pointer
///     assert_eq!(exiDocGetRootElement(d), n);
///     assert_eq!((*n).doc, d);
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNewNode(
    ns: exiNsPtr,
    name: *const exiChar,
) -> exiNodePtr {
    // SAFETY: the caller's contract; the nursery is live.
    unsafe { exiNewDocNode(nursery_for_new(), ns, name, ptr::null()) }
}

/// `xmlNewChild` / `xmlNewTextChild`: a new last child of `parent`.
/// With `ns` NULL the child takes `parent`'s namespace, as libxml2
/// does.
///
/// # Safety
///
/// `parent` is live; `ns` NULL or live; strings NUL-terminated.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<r xmlns='urn:x'/>"));
///     let r = exiDocGetRootElement(d);
///     let c = exiNewChild(r, null_mut(), s!("c"), s!("a < b"));
///     assert_eq!((*c).ns, (*r).ns);                                // the parent's namespace
///     assert_eq!(text(exiNodeGetContent(c)), "a < b");             // text, not markup
///     assert_eq!(kids(r), ["c"]);
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNewChild(
    parent: exiNodePtr,
    ns: exiNsPtr,
    name: *const exiChar,
    content: *const exiChar,
) -> exiNodePtr {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        unsafe {
            let (Some((mut d, p)), Some(local)) =
                (node(parent as *const RawCommon), cs(name))
            else {
                return ptr::null_mut();
            };
            let ns = if ns.is_null() && (*parent).r#type == EXI_ELEMENT_NODE {
                (*parent).ns
            } else {
                ns
            };
            let (uri, prefix) = ns_name(ns);
            let Some(content) = cs_opt(content) else {
                return ptr::null_mut();
            };
            let made = element_in(&mut d, uri, prefix, local, content)
                .and_then(|e| d.append_child(p, e).map(|()| e));
            match made {
                Ok(e) => d.raw(e) as exiNodePtr,
                Err(_) => ptr::null_mut(),
            }
        }
    })
}

/// `xmlNewTextChild`: the same as `exiNewChild` here.
///
/// # Safety
///
/// As `exiNewChild`.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<r/>"));
///     let r = exiDocGetRootElement(d);
///     let c = exiNewTextChild(r, null_mut(), s!("c"), s!("<b/>"));
///     assert_eq!(text(exiNodeGetContent(c)), "<b/>");
///     assert_eq!(exiChildElementCount(c), 0);
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNewTextChild(
    parent: exiNodePtr,
    ns: exiNsPtr,
    name: *const exiChar,
    content: *const exiChar,
) -> exiNodePtr {
    // SAFETY: the caller's contract.
    unsafe { exiNewChild(parent, ns, name, content) }
}

fn leaf(
    d: *const RawDoc,
    f: impl FnOnce(&mut Document<'_>) -> Option<NodeId>,
) -> exiNodePtr {
    guard(ptr::null_mut(), || {
        let d = if d.is_null() { nursery_for_new() } else { d as *mut RawDoc };
        // SAFETY: a live document from the caller, or the nursery.
        let Some(mut d) = (unsafe { doc(d) }) else { return ptr::null_mut() };
        let n = f(&mut d);
        ptr_of(&d, n)
    })
}

/// `xmlNewDocText`.
///
/// # Safety
///
/// `d` NULL or live; `content` NUL-terminated.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a/>"));
///     let a = exiDocGetRootElement(d);
///     let t = exiNewDocText(d, s!("hi"));
///     assert_eq!(exiNodeIsText(t), 1);
///     exiAddChild(a, t);
///     assert_eq!(text(exiNodeGetContent(a)), "hi");
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNewDocText(
    d: *const RawDoc,
    content: *const exiChar,
) -> exiNodePtr {
    // SAFETY: the caller's contract.
    let s = unsafe { cs(content) };
    leaf(d, |d| s.map(|s| d.new_text(s)))
}

/// `xmlNewDocTextLen`.
///
/// # Safety
///
/// `d` NULL or live; `content` valid for `len` bytes.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiNewDoc(s!("1.0"));
///     let t = exiNewDocTextLen(d, s!("hello"), 4);
///     assert_eq!(text(exiNodeGetContent(t)), "hell");
///     assert!(exiNewDocTextLen(d, s!("hello"), -1).is_null());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNewDocTextLen(
    d: exiDocPtr,
    content: *const exiChar,
    len: c_int,
) -> exiNodePtr {
    // SAFETY: the caller's contract.
    let s = unsafe { cs_len(content, len) };
    leaf(d, |d| s.map(|s| d.new_text(s)))
}

/// `xmlNewText`: a text node with no document yet.
///
/// # Safety
///
/// `content` is NUL-terminated.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let t = exiNewText(s!("hi"));                                // no document yet
///     let d = exiParseDoc(s!("<a/>"));
///     let a = exiDocGetRootElement(d);
///     assert_eq!(exiAddChild(a, t), t);
///     assert_eq!((*t).doc, d);
///     assert_eq!(text(exiNodeGetContent(a)), "hi");
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNewText(content: *const exiChar) -> exiNodePtr {
    // SAFETY: the caller's contract.
    unsafe { exiNewDocText(ptr::null(), content) }
}

/// `xmlNewTextLen`.
///
/// # Safety
///
/// `content` is valid for `len` bytes.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let t = exiNewTextLen(s!("hi there"), 2);
///     assert_eq!(text(exiNodeGetContent(t)), "hi");
///     exiFreeNode(t);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNewTextLen(
    content: *const exiChar,
    len: c_int,
) -> exiNodePtr {
    // SAFETY: the caller's contract.
    unsafe { exiNewDocTextLen(ptr::null_mut(), content, len) }
}

/// `xmlNewDocComment`.
///
/// # Safety
///
/// `d` NULL or live; `content` NUL-terminated.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a/>"));
///     let c = exiNewDocComment(d, s!(" note "));
///     assert_eq!((*c).r#type, EXI_COMMENT_NODE);
///     exiAddChild(exiDocGetRootElement(d), c);
///     assert_eq!(text(exiNodeGetContent(c)), " note ");
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNewDocComment(
    d: exiDocPtr,
    content: *const exiChar,
) -> exiNodePtr {
    // SAFETY: the caller's contract.
    let s = unsafe { cs(content) };
    leaf(d, |d| s.map(|s| d.new_comment(s)))
}

/// `xmlNewComment`.
///
/// # Safety
///
/// `content` is NUL-terminated.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let c = exiNewComment(s!("note"));
///     assert_eq!((*c).r#type, EXI_COMMENT_NODE);
///     assert_eq!(exiNodeIsText(c), 0);
///     exiFreeNode(c);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNewComment(content: *const exiChar) -> exiNodePtr {
    // SAFETY: the caller's contract.
    unsafe { exiNewDocComment(ptr::null_mut(), content) }
}

/// `xmlNewDocPI`.
///
/// # Safety
///
/// `d` NULL or live; strings NUL-terminated (`content` may be NULL).
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a/>"));
///     let pi = exiNewDocPI(d, s!("style"), s!("href='x.css'"));
///     assert_eq!((*pi).r#type, EXI_PI_NODE);
///     assert_eq!(name(pi), "style");
///     assert_eq!(text(exiNodeGetContent(pi)), "href='x.css'");
///     assert!(!exiNewDocPI(d, s!("empty"), null()).is_null());    // content may be NULL
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNewDocPI(
    d: exiDocPtr,
    name: *const exiChar,
    content: *const exiChar,
) -> exiNodePtr {
    // SAFETY: the caller's contract.
    let (n, c) = unsafe { (cs(name), cs_opt(content)) };
    leaf(d, |d| Some(d.new_pi(n?, c?.unwrap_or(""))))
}

/// `xmlNewPI`.
///
/// # Safety
///
/// As `exiNewDocPI`.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let pi = exiNewPI(s!("target"), s!("data"));
///     assert_eq!((*pi).r#type, EXI_PI_NODE);
///     assert_eq!(name(pi), "target");
///     exiFreeNode(pi);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNewPI(
    name: *const exiChar,
    content: *const exiChar,
) -> exiNodePtr {
    // SAFETY: the caller's contract.
    unsafe { exiNewDocPI(ptr::null_mut(), name, content) }
}

/// `xmlNewReference`: `&name;`, or `name` given as `&name;`.
///
/// # Safety
///
/// `d` NULL or live; `name` NUL-terminated.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a/>"));
///     let r = exiNewReference(d, s!("&nbsp;"));                    // or "nbsp"
///     assert_eq!((*r).r#type, EXI_ENTITY_REF_NODE);
///     assert_eq!(name(r), "nbsp");
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNewReference(
    d: *const RawDoc,
    name: *const exiChar,
) -> exiNodePtr {
    // SAFETY: the caller's contract.
    let n = unsafe { cs(name) }
        .map(|n| n.trim_start_matches('&').trim_end_matches(';'));
    leaf(d, |d| n.map(|n| d.new_entity_ref(n)))
}
