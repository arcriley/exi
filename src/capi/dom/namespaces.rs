// src/capi/dom/namespaces.rs
//
// C DOM namespace declarations
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use super::attributes::attr_name;
use super::*;

/// `xmlNewNs`: declares `prefix` (NULL: the default namespace) for
/// `href` on `node`.
///
/// # Safety
///
/// `n` live; strings NUL-terminated (`prefix` may be NULL).
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a/>"));
///     let a = exiDocGetRootElement(d);
///     let x = exiNewNs(a, s!("urn:x"), s!("x"));
///     assert_eq!(core::ffi::CStr::from_ptr((*x).href.cast()).to_str().unwrap(), "urn:x");
///     assert_eq!((*a).nsDef, x);                                   // declared on `a`
///     // A default namespace would move `a`, which is in none, into it: refused.
///     assert!(exiNewNs(a, s!("urn:d"), null()).is_null());
///     let d2 = exiParseDoc(s!("<b xmlns='urn:d'/>"));
///     let dflt = exiNewNs(exiDocGetRootElement(d2), s!("urn:d"), null());
///     assert!((*dflt).prefix.is_null());
///     exiFreeDoc(d);
///     exiFreeDoc(d2);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNewNs(
    n: exiNodePtr,
    href: *const exiChar,
    prefix: *const exiChar,
) -> exiNsPtr {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        let (Some((mut d, el)), Some(uri)) =
            (unsafe { node(n as *const RawCommon) }, unsafe { cs(href) })
        else {
            return ptr::null_mut();
        };
        // SAFETY: as above.
        let Some(prefix) = (unsafe { cs_opt(prefix) }) else {
            return ptr::null_mut();
        };
        d.declare_ns_raw(el, prefix, uri).unwrap_or(ptr::null_mut())
    })
}

/// `xmlSearchNs`: the declaration `prefix` (NULL: default) is bound to
/// at `node`.
///
/// # Safety
///
/// `n` live; `prefix` NULL or NUL-terminated.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a xmlns='urn:d' xmlns:x='urn:x'><b/></a>"));
///     let b = (*exiDocGetRootElement(d)).children;
///     let x = exiSearchNs(d, b, s!("x"));                          // found on the parent
///     assert_eq!(core::ffi::CStr::from_ptr((*x).href.cast()).to_str().unwrap(), "urn:x");
///     assert!(!exiSearchNs(d, b, null()).is_null());               // the default
///     assert!(exiSearchNs(d, b, s!("y")).is_null());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiSearchNs(
    _d: exiDocPtr,
    n: exiNodePtr,
    prefix: *const exiChar,
) -> exiNsPtr {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        let Some((mut d, id)) = (unsafe { node(n as *const RawCommon) })
        else {
            return ptr::null_mut();
        };
        // SAFETY: as above.
        let Some(prefix) = (unsafe { cs_opt(prefix) }) else {
            return ptr::null_mut();
        };
        d.ns_raw(id, prefix)
    })
}

/// `xmlSearchNsByHref`.
///
/// # Safety
///
/// `n` live; `href` NUL-terminated.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a xmlns:x='urn:x'><b/></a>"));
///     let b = (*exiDocGetRootElement(d)).children;
///     let x = exiSearchNsByHref(d, b, s!("urn:x"));
///     assert_eq!(core::ffi::CStr::from_ptr((*x).prefix.cast()).to_str().unwrap(), "x");
///     assert!(exiSearchNsByHref(d, b, s!("urn:y")).is_null());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiSearchNsByHref(
    _d: exiDocPtr,
    n: exiNodePtr,
    href: *const exiChar,
) -> exiNsPtr {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        let (Some((mut d, id)), Some(uri)) =
            (unsafe { node(n as *const RawCommon) }, unsafe { cs(href) })
        else {
            return ptr::null_mut();
        };
        d.ns_raw_by_href(id, uri)
    })
}

/// `xmlSetNs`: puts an element or attribute in `ns`'s namespace (NULL:
/// none).
///
/// # Safety
///
/// `n` live; `ns` NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a xmlns:x='urn:x'><b/></a>"));
///     let a = exiDocGetRootElement(d);
///     let b = (*a).children;
///     let x = exiSearchNs(d, a, s!("x"));
///     exiSetNs(b, x);
///     assert_eq!((*b).ns, x);
///     exiSetNs(b, null_mut());                                     // no namespace
///     assert!((*b).ns.is_null());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiSetNs(n: exiNodePtr, ns: exiNsPtr) {
    guard((), || {
        // SAFETY: the caller's contract.
        let Some((mut d, id)) = (unsafe { node(n as *const RawCommon) })
        else {
            return;
        };
        let Some(local) = d.name(id).map(|nm| nm.local_name().to_string())
        else {
            return;
        };
        let _ = d.rename(id, attr_name(ns, &local));
    })
}

/// `xmlGetNsList`: the declarations in scope at `node`, nearest first,
/// one per prefix, as a malloc'd NULL-terminated array (free with
/// `exiFree`); NULL if none.
///
/// # Safety
///
/// `n` is live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a xmlns:x='urn:x' xmlns:y='urn:y'><b xmlns:x='urn:x2'/></a>"));
///     let b = (*exiDocGetRootElement(d)).children;
///     let list = exiGetNsList(d, b);
///     let mut hrefs = Vec::new();
///     let mut i = 0;
///     while !(*list.add(i)).is_null() {
///         hrefs.push(core::ffi::CStr::from_ptr((**list.add(i)).href.cast()).to_str().unwrap());
///         i += 1;
///     }
///     assert_eq!(hrefs, ["urn:x2", "urn:y"]);                     // nearest first, one per prefix
///     exiFree(list.cast());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiGetNsList(
    _d: *const RawDoc,
    n: *const RawNode,
) -> *mut exiNsPtr {
    guard(ptr::null_mut(), || {
        let mut found: Vec<exiNsPtr> = Vec::new();
        let mut e = n;
        // SAFETY: walking live ancestors and their declarations.
        unsafe {
            while !e.is_null() && (*e).r#type == EXI_ELEMENT_NODE {
                let mut ns = (*e).nsDef;
                while !ns.is_null() {
                    if !found
                        .iter()
                        .any(|&o| cs((*o).prefix) == cs((*ns).prefix))
                    {
                        found.push(ns);
                    }
                    ns = (*ns).next;
                }
                e = (*e).parent;
            }
            if found.is_empty() {
                return ptr::null_mut();
            }
            let out =
                malloc((found.len() + 1) * core::mem::size_of::<exiNsPtr>())
                    as *mut exiNsPtr;
            if !out.is_null() {
                for (i, &ns) in found.iter().enumerate() {
                    *out.add(i) = ns;
                }
                *out.add(found.len()) = ptr::null_mut();
            }
            out
        }
    })
}
