// src/capi/dom/attributes.rs
//
// C DOM attributes
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use super::*;

/// The element and a name from (`ns`, `name`).
pub(super) fn attr_name<'a>(ns: *const RawNs, name: &'a str) -> Name<'a> {
    // SAFETY: the caller's live namespace or NULL.
    let (uri, prefix) = unsafe { ns_name(ns) };
    let n = Name::new(uri, name);
    match prefix {
        Some(p) => n.with_prefix(p),
        None => n,
    }
}

/// `name` as `prefix:local` resolved at `el`, as `xmlSetProp` does;
/// otherwise a name in no namespace.
fn qname_at<'a>(
    d: &mut Document<'_>,
    el: NodeId,
    name: &'a str,
) -> (*mut RawNs, &'a str) {
    if let Some((p, local)) = name.split_once(':') {
        let ns = d.ns_raw(el, Some(p));
        if !ns.is_null() {
            return (ns, local);
        }
    }
    (ptr::null_mut(), name)
}

fn set_prop(
    n: exiNodePtr,
    ns: *const RawNs,
    name: *const exiChar,
    value: *const exiChar,
    resolve: bool,
) -> exiAttrPtr {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's live node or NULL, and strings.
        let Some(local) = (unsafe { cs(name) }) else {
            return ptr::null_mut();
        };
        // SAFETY: as above.
        let Some(value) = (unsafe { cs_opt(value) }) else {
            return ptr::null_mut();
        };
        let value = value.unwrap_or("");
        if n.is_null() {
            // A detached attribute, in the nursery.
            // SAFETY: the nursery is live.
            let Some(mut d) = (unsafe { doc(nursery_for_new()) }) else {
                return ptr::null_mut();
            };
            return match d.new_attribute(attr_name(ns, local), value) {
                Ok(a) => d.raw(a) as exiAttrPtr,
                Err(_) => ptr::null_mut(),
            };
        }
        // SAFETY: as above.
        let Some((mut d, el)) = (unsafe { node(n as *const RawCommon) })
        else {
            return ptr::null_mut();
        };
        let (ns, local) = if resolve && ns.is_null() {
            qname_at(&mut d, el, local)
        } else {
            (ns as *mut RawNs, local)
        };
        match d.set_attribute(el, attr_name(ns, local), value) {
            Ok(a) => d.raw(a) as exiAttrPtr,
            Err(_) => ptr::null_mut(),
        }
    })
}

/// `xmlNewProp`: an attribute on `node` (one of the same name gets the
/// new value), or with `node` NULL a detached one.
///
/// # Safety
///
/// `node` NULL or live; strings NUL-terminated (`value` may be NULL).
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a/>"));
///     let a = exiDocGetRootElement(d);
///     let k = exiNewProp(a, s!("k"), s!("1"));
///     assert_eq!((*k).r#type, EXI_ATTRIBUTE_NODE);
///     assert_eq!(exiNewProp(a, s!("k"), s!("2")), exiHasProp(a, s!("k")));  // one k
///     assert_eq!(text(exiGetProp(a, s!("k"))), "2");
///     let loose = exiNewProp(null_mut(), s!("j"), s!("3"));        // detached
///     exiAddChild(a, loose.cast());                                // onto `a`
///     assert_eq!(text(exiGetProp(a, s!("j"))), "3");
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNewProp(
    n: exiNodePtr,
    name: *const exiChar,
    value: *const exiChar,
) -> exiAttrPtr {
    set_prop(n, ptr::null(), name, value, false)
}

/// `xmlNewNsProp`.
///
/// # Safety
///
/// As `exiNewProp`; `ns` NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a/>"));
///     let a = exiDocGetRootElement(d);
///     let x = exiNewNs(a, s!("urn:x"), s!("x"));
///     let k = exiNewNsProp(a, x, s!("k"), s!("v"));
///     assert_eq!((*k).ns, x);
///     assert_eq!(text(exiGetNsProp(a, s!("k"), s!("urn:x"))), "v");
///     assert!(exiGetNoNsProp(a, s!("k")).is_null());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNewNsProp(
    n: exiNodePtr,
    ns: exiNsPtr,
    name: *const exiChar,
    value: *const exiChar,
) -> exiAttrPtr {
    set_prop(n, ns, name, value, false)
}

/// `xmlSetProp`: `name` may be `prefix:local`, resolved at `node`.
///
/// # Safety
///
/// `node` live; strings NUL-terminated (`value` may be NULL).
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a xmlns:x='urn:x'/>"));
///     let a = exiDocGetRootElement(d);
///     exiSetProp(a, s!("x:k"), s!("in x"));                        // the prefix resolved at `a`
///     exiSetProp(a, s!("k"), s!("in none"));
///     assert_eq!(text(exiGetNsProp(a, s!("k"), s!("urn:x"))), "in x");
///     assert_eq!(text(exiGetNoNsProp(a, s!("k"))), "in none");
///     assert!(exiSetProp(null_mut(), s!("k"), s!("v")).is_null());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiSetProp(
    n: exiNodePtr,
    name: *const exiChar,
    value: *const exiChar,
) -> exiAttrPtr {
    if n.is_null() {
        return ptr::null_mut();
    }
    set_prop(n, ptr::null(), name, value, true)
}

/// `xmlSetNsProp`.
///
/// # Safety
///
/// As `exiSetProp`; `ns` NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a/>"));
///     let a = exiDocGetRootElement(d);
///     let x = exiNewNs(a, s!("urn:x"), s!("x"));
///     exiSetNsProp(a, x, s!("k"), s!("1"));
///     exiSetNsProp(a, x, s!("k"), s!("2"));                        // replaces
///     assert_eq!(text(exiGetNsProp(a, s!("k"), s!("urn:x"))), "2");
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiSetNsProp(
    n: exiNodePtr,
    ns: exiNsPtr,
    name: *const exiChar,
    value: *const exiChar,
) -> exiAttrPtr {
    if n.is_null() {
        return ptr::null_mut();
    }
    set_prop(n, ns, name, value, false)
}

/// The attribute of `n` named `local`: in namespace `uri`, in none
/// (`Some("")`), or in any (`None`, as `xmlHasProp`).
fn find_prop(n: *const RawNode, local: &str, uri: Option<&str>) -> exiAttrPtr {
    // SAFETY: walking a live element's attributes.
    unsafe {
        let Some((d, el)) = node(n as *const RawCommon) else {
            return ptr::null_mut();
        };
        for a in d.attributes(el) {
            if let Some(nm) = d.name(a) {
                if nm.local_name() == local
                    && uri.is_none_or(|u| u == nm.uri())
                {
                    return d.raw(a) as exiAttrPtr;
                }
            }
        }
    }
    ptr::null_mut()
}

/// `xmlHasProp`: the attribute named `name` in any namespace.
///
/// # Safety
///
/// `n` NULL or live; `name` NUL-terminated.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a xmlns:x='urn:x' x:k='1'/>"));
///     let a = exiDocGetRootElement(d);
///     let k = exiHasProp(a, s!("k"));                              // any namespace
///     assert_eq!((*k).r#type, EXI_ATTRIBUTE_NODE);
///     assert!(exiHasProp(a, s!("missing")).is_null());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiHasProp(
    n: *const RawNode,
    name: *const exiChar,
) -> exiAttrPtr {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        unsafe { cs(name) }.map_or(ptr::null_mut(), |l| find_prop(n, l, None))
    })
}

/// `xmlHasNsProp`: `nameSpace` NULL for no namespace.
///
/// # Safety
///
/// As `exiHasProp`.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a xmlns:x='urn:x' x:k='1' j='2'/>"));
///     let a = exiDocGetRootElement(d);
///     assert!(!exiHasNsProp(a, s!("k"), s!("urn:x")).is_null());
///     assert!(exiHasNsProp(a, s!("k"), null()).is_null());         // not in no namespace
///     assert!(!exiHasNsProp(a, s!("j"), null()).is_null());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiHasNsProp(
    n: *const RawNode,
    name: *const exiChar,
    nameSpace: *const exiChar,
) -> exiAttrPtr {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        let (Some(l), uri) = (unsafe { cs(name) }, unsafe { cs(nameSpace) })
        else {
            return ptr::null_mut();
        };
        find_prop(n, l, Some(uri.unwrap_or("")))
    })
}

fn prop_value(a: exiAttrPtr) -> *mut exiChar {
    if a.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: a live attribute found above.
    match unsafe { node(a as *const RawCommon) } {
        Some((d, id)) => out_str(&d.content(id)),
        None => ptr::null_mut(),
    }
}

/// `xmlGetProp`: malloc'd, or NULL. Any namespace.
///
/// # Safety
///
/// As `exiHasProp`.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a k='v &amp; w'/>"));
///     let a = exiDocGetRootElement(d);
///     assert_eq!(text(exiGetProp(a, s!("k"))), "v & w");
///     assert!(exiGetProp(a, s!("j")).is_null());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiGetProp(
    n: *const RawNode,
    name: *const exiChar,
) -> *mut exiChar {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        prop_value(unsafe { exiHasProp(n, name) })
    })
}

/// `xmlGetNoNsProp`.
///
/// # Safety
///
/// As `exiHasProp`.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a xmlns:x='urn:x' x:k='in x' k='in none'/>"));
///     let a = exiDocGetRootElement(d);
///     assert_eq!(text(exiGetNoNsProp(a, s!("k"))), "in none");
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiGetNoNsProp(
    n: *const RawNode,
    name: *const exiChar,
) -> *mut exiChar {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        prop_value(unsafe { exiHasNsProp(n, name, ptr::null()) })
    })
}

/// `xmlGetNsProp`.
///
/// # Safety
///
/// As `exiHasProp`.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a xmlns:x='urn:x' x:k='in x' k='in none'/>"));
///     let a = exiDocGetRootElement(d);
///     assert_eq!(text(exiGetNsProp(a, s!("k"), s!("urn:x"))), "in x");
///     assert!(exiGetNsProp(a, s!("k"), s!("urn:y")).is_null());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiGetNsProp(
    n: *const RawNode,
    name: *const exiChar,
    nameSpace: *const exiChar,
) -> *mut exiChar {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        prop_value(unsafe { exiHasNsProp(n, name, nameSpace) })
    })
}

/// `xmlRemoveProp`: unlinks and frees; 0, or -1.
///
/// # Safety
///
/// `a` NULL or live, not used again.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a k='v'/>"));
///     let a = exiDocGetRootElement(d);
///     assert_eq!(exiRemoveProp(exiHasProp(a, s!("k"))), 0);
///     assert!(exiHasProp(a, s!("k")).is_null());
///     assert_eq!(exiRemoveProp(null_mut()), -1);
///     assert_eq!(exiRemoveProp(a.cast()), -1);                     // not an attribute
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiRemoveProp(a: exiAttrPtr) -> c_int {
    guard(-1, || {
        // SAFETY: the caller's contract.
        match unsafe { node(a as *const RawCommon) } {
            Some((mut d, id)) if d.kind(id) == NodeKind::Attribute => {
                d.remove(id);
                0
            }
            _ => -1,
        }
    })
}

/// `xmlFreeProp`.
///
/// # Safety
///
/// As `exiRemoveProp`.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a k='v'/>"));
///     let a = exiDocGetRootElement(d);
///     exiFreeProp(exiHasProp(a, s!("k")));
///     assert!((*a).properties.is_null());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiFreeProp(a: exiAttrPtr) {
    // SAFETY: the caller's contract.
    unsafe { exiRemoveProp(a) };
}

/// `xmlUnsetProp`: the attribute in no namespace. 0, or -1 if there was
/// none.
///
/// # Safety
///
/// As `exiHasProp`.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a k='v'/>"));
///     let a = exiDocGetRootElement(d);
///     assert_eq!(exiUnsetProp(a, s!("k")), 0);
///     assert_eq!(exiUnsetProp(a, s!("k")), -1);                    // none left
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiUnsetProp(
    n: exiNodePtr,
    name: *const exiChar,
) -> c_int {
    // SAFETY: the caller's contract.
    unsafe { exiRemoveProp(exiHasNsProp(n, name, ptr::null())) }
}

/// `xmlUnsetNsProp`.
///
/// # Safety
///
/// As `exiHasProp`; `ns` NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a xmlns:x='urn:x' x:k='1' k='2'/>"));
///     let a = exiDocGetRootElement(d);
///     let x = exiSearchNs(d, a, s!("x"));
///     assert_eq!(exiUnsetNsProp(a, x, s!("k")), 0);
///     assert_eq!(text(exiGetProp(a, s!("k"))), "2");               // the one in no namespace
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiUnsetNsProp(
    n: exiNodePtr,
    ns: exiNsPtr,
    name: *const exiChar,
) -> c_int {
    // SAFETY: the caller's contract.
    unsafe {
        let href = if ns.is_null() { ptr::null() } else { (*ns).href };
        exiRemoveProp(exiHasNsProp(n, name, href))
    }
}
