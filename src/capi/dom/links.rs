// src/capi/dom/links.rs
//
// Linking, moving and copying C DOM nodes
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use super::*;

/// The text of a string text node, if `n` is one.
fn plain_text(d: &Document<'_>, n: NodeId) -> Option<String> {
    match (d.kind(n), d.value(n)) {
        (NodeKind::Text, Some(crate::Value::Str(s))) => Some(s.into()),
        _ => None,
    }
}

/// `xmlAddChild`: appends `cur` to `parent`. Text is merged into a text
/// `parent` or a text last child, and `cur` freed, as libxml2 does; the
/// node that holds the text is returned. An attribute goes on
/// `parent`'s attributes, replacing one of the same name.
///
/// # Safety
///
/// Both NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a>x</a>"));
///     let a = exiDocGetRootElement(d);
///     let held = exiAddChild(a, exiNewDocText(d, s!("y")));        // merged, and freed
///     assert_eq!(held, (*a).children);
///     assert_eq!(text(exiNodeGetContent(a)), "xy");
///     let b = exiNewDocNode(d, null_mut(), s!("b"), null());
///     assert_eq!(exiAddChild(a, b), b);
///     assert_eq!((*a).last, b);
///     assert!(exiAddChild(a, a).is_null());
///     let c = exiParseDoc(s!("<c>x</c>"));
///     let t = (*exiDocGetRootElement(c)).children;
///     assert_eq!(exiAddChild(exiDocGetRootElement(c), t), t);   // already last: stays
///     assert_eq!(text(exiNodeGetContent(t)), "x");
///     exiFreeDoc(c);
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiAddChild(
    parent: exiNodePtr,
    cur: exiNodePtr,
) -> exiNodePtr {
    guard(ptr::null_mut(), || {
        if parent.is_null() || cur.is_null() || parent == cur {
            return ptr::null_mut();
        }
        // SAFETY: the caller's contract.
        let Some((mut d, p)) = (unsafe { node(parent as *const RawCommon) })
        else {
            return ptr::null_mut();
        };
        let Some(c) = bring(&mut d, cur as *mut RawCommon) else {
            return ptr::null_mut();
        };
        if let Some(t) = plain_text(&d, c) {
            // Out first, so that it is never merged into itself.
            if d.parent(c) == Some(p) {
                d.unlink(c);
            }
            if plain_text(&d, p).is_some() {
                let _ = d.add_content(p, &t);
                d.remove(c);
                return d.raw(p) as exiNodePtr;
            }
            if let Some(last) =
                d.last_child(p).filter(|&l| plain_text(&d, l).is_some())
            {
                let _ = d.add_content(last, &t);
                d.remove(c);
                return d.raw(last) as exiNodePtr;
            }
        }
        let ok = if d.kind(c) == NodeKind::Attribute {
            d.attach_attribute(p, c)
        } else {
            d.append_child(p, c)
        };
        if ok.is_ok() { cur } else { ptr::null_mut() }
    })
}

/// `xmlAddChildList`: `cur` and its following siblings. Returns the
/// last added.
///
/// # Safety
///
/// As `exiAddChild`; `cur` heads a list of unlinked siblings.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<r><from><a/><b/></from><to/></r>"));
///     let r = exiDocGetRootElement(d);
///     let (from, to) = ((*r).children, (*r).last);
///     let last = exiAddChildList(to, (*from).children);
///     assert_eq!(name(last), "b");
///     assert_eq!(kids(to), ["a", "b"]);
///     assert!(kids(from).is_empty());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiAddChildList(
    parent: exiNodePtr,
    cur: exiNodePtr,
) -> exiNodePtr {
    let mut last = ptr::null_mut();
    let mut c = cur;
    while !c.is_null() {
        // SAFETY: the caller's contract.
        let next = unsafe { (*c).next };
        // SAFETY: as above.
        last = unsafe { exiAddChild(parent, c) };
        if last.is_null() {
            return ptr::null_mut();
        }
        c = next;
    }
    last
}

fn add_sibling(cur: exiNodePtr, elem: exiNodePtr, after: bool) -> exiNodePtr {
    guard(ptr::null_mut(), || {
        if cur.is_null() || elem.is_null() || cur == elem {
            return ptr::null_mut();
        }
        // SAFETY: live nodes from the caller.
        let Some((mut d, c)) = (unsafe { node(cur as *const RawCommon) })
        else {
            return ptr::null_mut();
        };
        let Some(e) = bring(&mut d, elem as *mut RawCommon) else {
            return ptr::null_mut();
        };
        if let (Some(t), Some(_)) = (plain_text(&d, e), plain_text(&d, c)) {
            let _ = if after {
                d.add_content(c, &t)
            } else {
                let mut s = t;
                s.push_str(&d.content(c));
                d.set_content(c, &s)
            };
            d.remove(e);
            return cur;
        }
        let ok =
            if after { d.insert_after(c, e) } else { d.insert_before(c, e) };
        if ok.is_ok() { elem } else { ptr::null_mut() }
    })
}

/// `xmlAddNextSibling`.
///
/// # Safety
///
/// Both NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<r><a/><c/></r>"));
///     let r = exiDocGetRootElement(d);
///     let b = exiNewDocNode(d, null_mut(), s!("b"), null());
///     assert_eq!(exiAddNextSibling((*r).children, b), b);
///     assert_eq!(kids(r), ["a", "b", "c"]);
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiAddNextSibling(
    cur: exiNodePtr,
    elem: exiNodePtr,
) -> exiNodePtr {
    add_sibling(cur, elem, true)
}

/// `xmlAddPrevSibling`.
///
/// # Safety
///
/// Both NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<r><b/></r>"));
///     let r = exiDocGetRootElement(d);
///     let a = exiNewDocNode(d, null_mut(), s!("a"), null());
///     assert_eq!(exiAddPrevSibling((*r).children, a), a);
///     assert_eq!(kids(r), ["a", "b"]);
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiAddPrevSibling(
    cur: exiNodePtr,
    elem: exiNodePtr,
) -> exiNodePtr {
    add_sibling(cur, elem, false)
}

/// `xmlAddSibling`: after the last sibling of `cur`.
///
/// # Safety
///
/// Both NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<r><a/><b/></r>"));
///     let r = exiDocGetRootElement(d);
///     let z = exiNewDocNode(d, null_mut(), s!("z"), null());
///     exiAddSibling((*r).children, z);                             // after the last, b
///     assert_eq!(kids(r), ["a", "b", "z"]);
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiAddSibling(
    cur: exiNodePtr,
    elem: exiNodePtr,
) -> exiNodePtr {
    let mut last = cur;
    // SAFETY: walking live siblings.
    unsafe {
        while !last.is_null() && !(*last).next.is_null() {
            last = (*last).next;
        }
    }
    add_sibling(last, elem, true)
}

/// `xmlUnlinkNode`. The node stays its document's until freed.
///
/// # Safety
///
/// `cur` is NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<r><a/><b/></r>"));
///     let r = exiDocGetRootElement(d);
///     let a = (*r).children;
///     exiUnlinkNode(a);
///     assert_eq!(kids(r), ["b"]);
///     assert!((*a).parent.is_null() && (*a).next.is_null());
///     assert_eq!((*a).doc, d);                                     // still the document's
///     exiAddChild(r, a);                                           // and can go back
///     assert_eq!(kids(r), ["b", "a"]);
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiUnlinkNode(cur: exiNodePtr) {
    guard((), || {
        // SAFETY: the caller's contract.
        if let Some((mut d, n)) = unsafe { node(cur as *const RawCommon) } {
            d.unlink(n);
        }
    })
}

/// `xmlFreeNode`: frees `cur` and everything inside it, unlinking it
/// first. A document is freed as `exiFreeDoc`.
///
/// # Safety
///
/// `cur` is NULL or live, and not used again.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<r><a><deep/></a><b/></r>"));
///     let r = exiDocGetRootElement(d);
///     exiFreeNode((*r).children);                                  // unlinked first
///     assert_eq!(kids(r), ["b"]);
///     exiFreeNode(null_mut());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiFreeNode(cur: exiNodePtr) {
    if cur.is_null() {
        return;
    }
    // SAFETY: the caller's contract.
    if unsafe { (*cur).r#type } == EXI_DOCUMENT_NODE {
        // SAFETY: as above.
        return unsafe { exiFreeDoc(cur as exiDocPtr) };
    }
    guard((), || {
        // SAFETY: the caller's contract.
        if let Some((mut d, n)) = unsafe { node(cur as *const RawCommon) } {
            d.remove(n);
        }
    })
}

/// `xmlFreeNodeList`: `cur` and its following siblings.
///
/// # Safety
///
/// As `exiFreeNode`.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<r><a/><b/><c/></r>"));
///     let r = exiDocGetRootElement(d);
///     exiFreeNodeList((*(*r).children).next);                      // b and c
///     assert_eq!(kids(r), ["a"]);
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiFreeNodeList(cur: exiNodePtr) {
    let mut c = cur;
    while !c.is_null() {
        // SAFETY: the caller's contract.
        let next = unsafe { (*c).next };
        // SAFETY: as above.
        unsafe { exiFreeNode(c) };
        c = next;
    }
}

/// `xmlReplaceNode`: puts `cur` where `old` is; returns `old`,
/// unlinked. With `cur` NULL, unlinks `old`.
///
/// # Safety
///
/// Both NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<r><a/><b/><c/></r>"));
///     let r = exiDocGetRootElement(d);
///     let b = (*(*r).children).next;
///     let x = exiNewDocNode(d, null_mut(), s!("x"), null());
///     assert_eq!(exiReplaceNode(b, x), b);
///     assert_eq!(kids(r), ["a", "x", "c"]);
///     assert!((*b).parent.is_null());
///     exiReplaceNode(x, null_mut());                               // only unlinks
///     assert_eq!(kids(r), ["a", "c"]);
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiReplaceNode(
    old: exiNodePtr,
    cur: exiNodePtr,
) -> exiNodePtr {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        let Some((mut d, o)) = (unsafe { node(old as *const RawCommon) })
        else {
            return ptr::null_mut();
        };
        if cur.is_null() {
            d.unlink(o);
            return old;
        }
        let Some(c) = bring(&mut d, cur as *mut RawCommon) else {
            return ptr::null_mut();
        };
        if d.replace(o, c).is_ok() { old } else { ptr::null_mut() }
    })
}

/// `xmlCopyNode`: `extended` 1 copies everything inside; 0 and 2 copy
/// the node with its attributes and namespace declarations.
///
/// # Safety
///
/// `n` is live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a k='v'><b/></a>"));
///     let a = exiDocGetRootElement(d);
///     let (deep, shallow) = (exiCopyNode(a, 1), exiCopyNode(a, 2));
///     assert_eq!(kids(deep), ["b"]);
///     assert!(kids(shallow).is_empty());
///     assert_eq!(text(exiGetProp(shallow, s!("k"))), "v");
///     assert!((*deep).parent.is_null());                           // unlinked, in `d`
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiCopyNode(
    n: exiNodePtr,
    extended: c_int,
) -> exiNodePtr {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        let Some((mut d, id)) = (unsafe { node(n as *const RawCommon) })
        else {
            return ptr::null_mut();
        };
        match d.copy(id, extended == 1) {
            Ok(c) => d.raw(c) as exiNodePtr,
            Err(_) => ptr::null_mut(),
        }
    })
}

/// `xmlDocCopyNode`: a copy in document `d`.
///
/// # Safety
///
/// `n` and `d` are live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let (d, other) = (exiParseDoc(s!("<a><b/></a>")), exiNewDoc(s!("1.0")));
///     let copy = exiDocCopyNode(exiDocGetRootElement(d), other, 1);
///     assert_eq!((*copy).doc, other);
///     exiDocSetRootElement(other, copy);
///     assert_eq!(kids(exiDocGetRootElement(other)), ["b"]);
///     exiFreeDoc(d);
///     exiFreeDoc(other);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiDocCopyNode(
    n: exiNodePtr,
    d: exiDocPtr,
    extended: c_int,
) -> exiNodePtr {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        let (Some((src, id)), Some(mut dst)) =
            (unsafe { node(n as *const RawCommon) }, unsafe { doc(d) })
        else {
            return ptr::null_mut();
        };
        let made = if ptr::eq(src.as_raw(), dst.as_raw()) {
            dst.copy(id, extended == 1)
        } else {
            dst.import(&src, id, extended == 1)
        };
        match made {
            Ok(c) => dst.raw(c) as exiNodePtr,
            Err(_) => ptr::null_mut(),
        }
    })
}
