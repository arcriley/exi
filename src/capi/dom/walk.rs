// src/capi/dom/walk.rs
//
// Walking C DOM elements
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use super::*;

/// # Safety
///
/// `c` NULL or live.
unsafe fn elem_from(mut c: *mut RawNode, forward: bool) -> exiNodePtr {
    // SAFETY: the caller's contract.
    unsafe {
        while !c.is_null() && (*c).r#type != EXI_ELEMENT_NODE {
            c = if forward { (*c).next } else { (*c).prev };
        }
    }
    c
}

/// `xmlFirstElementChild`.
///
/// # Safety
///
/// `n` NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<r>t<a/>u<b/>v</r>"));
///     let r = exiDocGetRootElement(d);
///     assert_eq!(name(exiFirstElementChild(r)), "a");              // past the text
///     assert!(exiFirstElementChild(exiFirstElementChild(r)).is_null());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiFirstElementChild(n: exiNodePtr) -> exiNodePtr {
    // SAFETY: the caller's contract.
    match unsafe { n.as_ref() } {
        // SAFETY: as above.
        Some(n) => unsafe { elem_from(n.children, true) },
        None => ptr::null_mut(),
    }
}

/// `xmlLastElementChild`.
///
/// # Safety
///
/// `n` NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<r>t<a/>u<b/>v</r>"));
///     let r = exiDocGetRootElement(d);
///     assert_eq!(name(exiLastElementChild(r)), "b");
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiLastElementChild(n: exiNodePtr) -> exiNodePtr {
    // SAFETY: the caller's contract.
    match unsafe { n.as_ref() } {
        // SAFETY: as above.
        Some(n) => unsafe { elem_from(n.last, false) },
        None => ptr::null_mut(),
    }
}

/// `xmlNextElementSibling`.
///
/// # Safety
///
/// `n` NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<r><a/>u<b/></r>"));
///     let r = exiDocGetRootElement(d);
///     let b = exiNextElementSibling(exiFirstElementChild(r));
///     assert_eq!(name(b), "b");
///     assert!(exiNextElementSibling(b).is_null());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNextElementSibling(n: exiNodePtr) -> exiNodePtr {
    // SAFETY: the caller's contract.
    match unsafe { n.as_ref() } {
        // SAFETY: as above.
        Some(n) => unsafe { elem_from(n.next, true) },
        None => ptr::null_mut(),
    }
}

/// `xmlPreviousElementSibling`.
///
/// # Safety
///
/// `n` NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<r><a/>u<b/></r>"));
///     let r = exiDocGetRootElement(d);
///     assert_eq!(name(exiPreviousElementSibling(exiLastElementChild(r))), "a");
///     assert!(exiPreviousElementSibling(null_mut()).is_null());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiPreviousElementSibling(
    n: exiNodePtr,
) -> exiNodePtr {
    // SAFETY: the caller's contract.
    match unsafe { n.as_ref() } {
        // SAFETY: as above.
        Some(n) => unsafe { elem_from(n.prev, false) },
        None => ptr::null_mut(),
    }
}

/// `xmlChildElementCount`.
///
/// # Safety
///
/// `n` NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<r>t<a/><!--c--><b/></r>"));
///     assert_eq!(exiChildElementCount(exiDocGetRootElement(d)), 2);
///     assert_eq!(exiChildElementCount(null_mut()), 0);
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiChildElementCount(n: exiNodePtr) -> c_ulong {
    let mut k = 0;
    // SAFETY: the caller's contract.
    unsafe {
        let mut c = if n.is_null() {
            ptr::null_mut()
        } else {
            elem_from((*n).children, true)
        };
        while !c.is_null() {
            k += 1;
            c = elem_from((*c).next, true);
        }
    }
    k
}

/// The global ids of a name, if the document's tables hold it: compare
/// with a node's `uriId` and `localId`. 1 if found, else 0.
///
/// # Safety
///
/// `d` live; strings NUL-terminated; the outputs point to `uint32_t`.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a xmlns='urn:x'/>"));
///     let a = exiDocGetRootElement(d);
///     let (mut uri, mut local) = (0, 0);
///     assert_eq!(exiNameLookup(d, s!("urn:x"), s!("a"), &mut uri, &mut local), 1);
///     assert_eq!(((*a).uriId, (*a).localId), (uri, local));        // compare names as numbers
///     assert_eq!(exiNameLookup(d, s!("urn:x"), s!("never-seen"), &mut uri, &mut local), 0);
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNameLookup(
    d: *const RawDoc,
    uri: *const exiChar,
    local: *const exiChar,
    uriId: *mut u32,
    localId: *mut u32,
) -> c_int {
    guard(0, || {
        // SAFETY: the caller's contract.
        unsafe {
            let (Some(d), Some(l)) = (doc(d), cs(local)) else { return 0 };
            match d.lookup_name(cs(uri).unwrap_or(""), l) {
                Some(g) => {
                    if !uriId.is_null() {
                        *uriId = g.uri.index();
                    }
                    if !localId.is_null() {
                        *localId = g.local.index();
                    }
                    1
                }
                None => 0,
            }
        }
    })
}
