// src/capi/dom/document.rs
//
// C document ownership and roots
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use super::*;

/// `xmlNewDoc`. The document uses its thread's string tables.
///
/// # Safety
///
/// `version` is NULL or NUL-terminated.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiNewDoc(s!("1.0"));
///     assert_eq!((*d).r#type, EXI_DOCUMENT_NODE);
///     assert!(exiDocGetRootElement(d).is_null());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNewDoc(_version: *const exiChar) -> exiDocPtr {
    guard(ptr::null_mut(), || Document::new(default_strings()).into_raw())
}

/// A new document whose names go in `strings` (an `exi_strings` that
/// outlives it), so its name ids match readers and writers using the
/// same tables.
///
/// # Safety
///
/// `strings` is a live `exi_strings`.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     use exi::capi::{exi_strings_free, exi_strings_new};
///     let strings = exi_strings_new(null());
///     let d = exiNewDocWithStrings(s!("1.0"), strings);
///     let a = exiNewDocNode(d, null_mut(), s!("a"), null());
///     exiDocSetRootElement(d, a);
///     let (mut uri, mut local) = (0, 0);
///     assert_eq!(exiNameLookup(d, s!(""), s!("a"), &mut uri, &mut local), 1);
///     assert_eq!(((*a).uriId, (*a).localId), (uri, local));      // ids from `strings`
///     assert!(exiNewDocWithStrings(s!("1.0"), null_mut()).is_null());
///     exiFreeDoc(d);
///     exi_strings_free(strings);                                  // after the document
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNewDocWithStrings(
    _version: *const exiChar,
    strings: *mut exi_strings,
) -> exiDocPtr {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        match unsafe { strings_of(strings) } {
            Some(s) => Document::new(s).into_raw(),
            None => ptr::null_mut(),
        }
    })
}

/// # Safety
///
/// `s` is NULL or a live handle.
pub(super) unsafe fn strings_of<'a>(s: *mut exi_strings) -> Option<&'a GlobalStrings> {
    let o = s as *mut crate::capi::imp::StringsObj;
    // SAFETY: the caller's contract.
    unsafe {
        o.as_ref()
            .filter(|o| o.magic == crate::capi::imp::MAGIC_STRINGS)
            .map(|o| &o.strings)
    }
}

/// `xmlFreeDoc`: the document and every node in it, linked or not.
///
/// # Safety
///
/// `d` is NULL or a live document, not used again.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a><b/></a>"));
///     let loose = exiNewDocNode(d, null_mut(), s!("c"), null());   // never linked
///     assert!(!loose.is_null());
///     exiFreeDoc(d);                                               // frees both
///     exiFreeDoc(null_mut());                                      // no-op
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiFreeDoc(d: exiDocPtr) {
    // SAFETY: the caller's contract; `doc` checks the node type.
    if d == nursery() || unsafe { doc(d) }.is_none() {
        return;
    }
    // SAFETY: as above.
    guard((), || drop(unsafe { Document::<'static>::from_raw(d) }));
}

/// `xmlDocGetRootElement`.
///
/// # Safety
///
/// `d` is NULL or live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<!--first--><a/>"));
///     assert_eq!(name(exiDocGetRootElement(d)), "a");
///     assert!(exiDocGetRootElement(null()).is_null());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiDocGetRootElement(d: *const RawDoc) -> exiNodePtr {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        let Some(d) = (unsafe { doc(d) }) else { return ptr::null_mut() };
        ptr_of(&d, d.root())
    })
}

/// `xmlDocSetRootElement`: returns the old root, unlinked, or NULL.
///
/// # Safety
///
/// `d` and `root` are live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a/>"));
///     let b = exiNewDocNode(d, null_mut(), s!("b"), null());
///     let old = exiDocSetRootElement(d, b);
///     assert_eq!(name(old), "a");
///     assert!((*old).parent.is_null());                            // unlinked
///     assert_eq!(exiDocGetRootElement(d), b);
///     exiFreeNode(old);
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiDocSetRootElement(
    d: exiDocPtr,
    root: exiNodePtr,
) -> exiNodePtr {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        let Some(mut d) = (unsafe { doc(d) }) else { return ptr::null_mut() };
        let Some(r) = bring(&mut d, root as *mut RawCommon) else {
            return ptr::null_mut();
        };
        match d.set_root(r) {
            Ok(old) => ptr_of(&d, old),
            Err(_) => ptr::null_mut(),
        }
    })
}

/// `xmlCopyDoc`: with `recursive` 0, the document without its children.
///
/// # Safety
///
/// `d` is live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a><b/></a>"));
///     let (full, bare) = (exiCopyDoc(d, 1), exiCopyDoc(d, 0));
///     assert_eq!(kids(exiDocGetRootElement(full)), ["b"]);
///     assert!(exiDocGetRootElement(bare).is_null());               // no children
///     for x in [d, full, bare] { exiFreeDoc(x); }
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiCopyDoc(
    d: exiDocPtr,
    recursive: c_int,
) -> exiDocPtr {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        let Some(src) = (unsafe { doc(d) }) else { return ptr::null_mut() };
        let mut out = Document::new(src.strings());
        if let Some(dt) = src.doctype() {
            out.set_doctype(dt);
        }
        if recursive != 0 {
            let top = src.document_node();
            for c in src.children(top) {
                if src.kind(c) == NodeKind::Doctype {
                    continue;
                }
                match out
                    .import(&src, c, true)
                    .and_then(|n| out.append_child(out.document_node(), n))
                {
                    Ok(()) => {}
                    Err(_) => return ptr::null_mut(),
                }
            }
        }
        out.into_raw()
    })
}
