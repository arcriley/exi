// src/capi/grammars.rs
//
// C grammar set handles
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use super::*;

/// The schema-less grammar set: static; retain and release do nothing
/// to it.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let g = exi_grammar_set_schemaless();
///     assert_eq!(g, exi_grammar_set_schemaless());                 // one static set
///     exi_grammar_set_release(exi_grammar_set_retain(g));          // no counting
///     let mut d = [0 as core::ffi::c_char; EXI_DIGEST_LEN];
///     assert_eq!(exi_grammar_set_digest(g, d.as_mut_ptr()), EXI_E_ARG);   // no .exig form
/// }
/// ```
#[unsafe(no_mangle)]
pub extern "C" fn exi_grammar_set_schemaless() -> *mut exi_grammar_set {
    imp::schemaless() as *mut exi_grammar_set
}

/// Adds a reference; returns `g`.
///
/// # Safety
///
/// `g` is a live grammar set.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
/// # #[cfg(feature = "exig")] {
/// # let mut b = exi::grammar::GrammarSet::builder();
/// # let empty = b.empty_type(None);
/// # let a = b.element(exi::OwnedName::new("", "a"), empty, false);
/// # b.global(a);
/// # let file = b.build().unwrap().to_exig().unwrap();
///     let mut g = null_mut();
///     assert_eq!(exi_grammar_set_from_exig(file.as_ptr(), file.len(), &mut g), EXI_OK);
///     let mut cfg = reader_config(&byte);
///     cfg.grammars = exi_grammar_set_retain(g);                    // a second reference
///     exi_grammar_set_release(g);                                  // the first
///     let r = exi_reader_new(&cfg);                                // the set is still live
///     assert!(!r.is_null());
///     exi_reader_free(r);
///     exi_grammar_set_release(cfg.grammars);                       // freed here
/// # }
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_grammar_set_retain(
    g: *mut exi_grammar_set,
) -> *mut exi_grammar_set {
    // SAFETY: the caller guarantees a live set.
    if unsafe { grammar_set(g) }.is_some() {
        // SAFETY: as above.
        unsafe { imp::retain(g as *mut GrammarSetObj) };
    }
    g
}

/// Drops a reference; the set is freed at zero. NULL is a no-op.
///
/// # Safety
///
/// `g` is NULL or a live grammar set the caller holds a reference to.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
/// # #[cfg(feature = "exig")] {
/// # let mut b = exi::grammar::GrammarSet::builder();
/// # let empty = b.empty_type(None);
/// # let a = b.element(exi::OwnedName::new("", "a"), empty, false);
/// # b.global(a);
/// # let file = b.build().unwrap().to_exig().unwrap();
///     let mut g = null_mut();
///     assert_eq!(exi_grammar_set_from_exig(file.as_ptr(), file.len(), &mut g), EXI_OK);
///     let r = exi_reader_new(&{ let mut c = reader_config(&byte); c.grammars = g; c });
///     exi_grammar_set_release(g);                                  // the reader holds its own
///     let mut ev = core::mem::zeroed::<exi_event>();
///     exi_reader_feed(r, [0x80u8, 0x00].as_ptr().cast(), 2, EXI_FEED_FINAL, null_mut());
///     assert_eq!(exi_reader_next(r, &mut ev), EXI_OK);             // SD
///     assert_eq!(exi_reader_next(r, &mut ev), EXI_OK);             // SE(a)
///     assert_eq!(ev.r#type, EXI_EV_SE);
///     exi_reader_free(r);                                          // and drops it
///     exi_grammar_set_release(null_mut());                         // no-op
/// # }
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_grammar_set_release(g: *mut exi_grammar_set) {
    // SAFETY: the caller guarantees NULL or a live set.
    if unsafe { grammar_set(g) }.is_some() {
        // SAFETY: the caller holds a reference.
        unsafe { imp::release(g as *mut GrammarSetObj) };
    }
}

/// The fixed numbers of a declared name; `EXI_E_ARG` when it is not an
/// initial entry, or an output is NULL.
///
/// # Safety
///
/// `g` is live; `uri_id` and `local_id` are writable.
///
/// ```
/// use exi::capi::*;
/// let s = |t: &str| exi_str { ptr: t.as_ptr().cast(), len: t.len() };
/// let g = exi_grammar_set_schemaless();
/// let (mut u, mut l) = (0, 0);
/// unsafe {
///     let xml = "http://www.w3.org/XML/1998/namespace";
///     assert_eq!(exi_grammar_set_name_id(g, s(xml), s("lang"), &mut u, &mut l), EXI_OK);
///     assert_eq!((u, l), (1, 2));                              // base, id, lang, space
///     assert_eq!(exi_grammar_set_name_id(g, s(""), s("nope"), &mut u, &mut l), EXI_E_ARG);
///     assert_eq!(exi_grammar_set_name_id(g, s(xml), s("lang"), core::ptr::null_mut(), &mut l), EXI_E_ARG);
///     // A pointer that is not a grammar set is refused, not used.
///     let mut not_a_set = [0u64; 8];
///     let bogus = not_a_set.as_mut_ptr().cast::<exi_grammar_set>();
///     assert_eq!(exi_grammar_set_name_id(bogus, s(xml), s("lang"), &mut u, &mut l), EXI_E_ARG);
///     assert_eq!(exi_grammar_set_retain(bogus), bogus);        // nothing done
///     exi_grammar_set_release(bogus);
///     assert_eq!(not_a_set, [0; 8]);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_grammar_set_name_id(
    g: *const exi_grammar_set,
    uri: exi_str,
    local: exi_str,
    uri_id: *mut u32,
    local_id: *mut u32,
) -> exi_status {
    guard(EXI_E_INTERNAL, || {
        // SAFETY: the caller guarantees the pointers and strings.
        let (Some(o), Some(u), Some(l)) =
            (unsafe { grammar_set(g) }, unsafe { str_of(uri) }, unsafe {
                str_of(local)
            })
        else {
            return EXI_E_ARG;
        };
        if uri_id.is_null() || local_id.is_null() {
            return EXI_E_ARG;
        }
        match o.set.name_id(u, l) {
            Some(id) => {
                // SAFETY: the caller guarantees writable outputs.
                unsafe {
                    uri_id.write(id.uri);
                    local_id.write(id.local);
                }
                EXI_OK
            }
            None => EXI_E_ARG,
        }
    })
}

/// A grammar set from an `.exig` file, with one reference (release it
/// with `exi_grammar_set_release`). NULL `out` or data is `EXI_E_ARG`;
/// a file that fails its checks returns that error, and `*out` is left
/// unchanged.
///
/// ```
/// use exi::capi::*;
/// # #[cfg(feature = "xsd")] {
/// let xsd = br#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema"><xs:element name="a"/></xs:schema>"#;
/// let file = exi::grammar::GrammarSet::from_xsd(xsd).unwrap().to_exig().unwrap();
/// let mut g: *mut exi_grammar_set = core::ptr::null_mut();
/// unsafe {
///     assert_eq!(exi_grammar_set_from_exig(file.as_ptr(), file.len(), &mut g), EXI_OK);
///     let mut digest = [0 as core::ffi::c_char; EXI_DIGEST_LEN];
///     assert_eq!(exi_grammar_set_digest(g, digest.as_mut_ptr()), EXI_OK);
///     let d = core::ffi::CStr::from_ptr(digest.as_ptr()).to_str().unwrap();
///     assert_eq!(d, exi::grammar::GrammarSet::from_exig(&file).unwrap().digest().unwrap());
///
///     extern "C" fn collect(user: *mut core::ffi::c_void, data: *const u8, len: usize) -> exi_status {
///         let v = unsafe { &mut *(user as *mut Vec<u8>) };
///         v.extend_from_slice(unsafe { core::slice::from_raw_parts(data, len) });
///         EXI_OK
///     }
///     let mut again: Vec<u8> = Vec::new();
///     assert_eq!(exi_grammar_set_to_exig(g, Some(collect), &mut again as *mut _ as *mut _), EXI_OK);
///     assert_eq!(again, file);
///     exi_grammar_set_release(g);
///
///     assert_eq!(exi_grammar_set_from_exig(b"\x80".as_ptr(), 1, &mut g), EXI_E_HEADER);
///     assert_eq!(exi_grammar_set_to_exig(exi_grammar_set_schemaless(), Some(collect), &mut again as *mut _ as *mut _), EXI_E_ARG);
/// }
/// # }
/// ```
///
/// # Safety
///
/// `data` is readable for `len` bytes; `out` is writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_grammar_set_from_exig(
    data: *const u8,
    len: usize,
    out: *mut *mut exi_grammar_set,
) -> exi_status {
    guard(EXI_E_INTERNAL, || {
        if out.is_null() || (data.is_null() && len != 0) {
            return EXI_E_ARG;
        }
        let bytes: &[u8] = if len == 0 {
            &[]
        } else {
            // SAFETY: the caller guarantees `data` for `len` bytes.
            unsafe { core::slice::from_raw_parts(data, len) }
        };
        match crate::grammar::GrammarSet::from_exig(bytes) {
            Ok(set) => {
                let obj = Box::new(GrammarSetObj {
                    magic: MAGIC_GRAMMARS,
                    refs: core::sync::atomic::AtomicUsize::new(1),
                    is_static: false,
                    set,
                });
                // SAFETY: the caller guarantees `out` is writable.
                unsafe {
                    out.write(Box::into_raw(obj) as *mut exi_grammar_set)
                };
                EXI_OK
            }
            Err(e) => status_of(e.kind()),
        }
    })
}

/// Writes the set's `.exig` file through `write` (called one or more
/// times with `user`); a status other than `EXI_OK` from it stops the
/// writing with that status. Schema-less sets have no `.exig` form:
/// `EXI_E_ARG`.
///
/// # Safety
///
/// `g` is live.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
/// # #[cfg(feature = "exig")] {
/// # let mut b = exi::grammar::GrammarSet::builder();
/// # let empty = b.empty_type(None);
/// # let a = b.element(exi::OwnedName::new("", "a"), empty, false);
/// # b.global(a);
/// # let file = b.build().unwrap().to_exig().unwrap();
///     let mut g = null_mut();
///     assert_eq!(exi_grammar_set_from_exig(file.as_ptr(), file.len(), &mut g), EXI_OK);
///     extern "C" fn refuse(_: *mut core::ffi::c_void, _: *const u8, _: usize) -> exi_status { EXI_E_IO }
///     assert_eq!(exi_grammar_set_to_exig(g, Some(refuse), null_mut()), EXI_E_IO);   // its status
///     assert_eq!(exi_grammar_set_to_exig(g, None, null_mut()), EXI_E_ARG);
///     exi_grammar_set_release(g);
/// # }
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_grammar_set_to_exig(
    g: *const exi_grammar_set,
    write: Option<extern "C" fn(*mut c_void, *const u8, usize) -> exi_status>,
    user: *mut c_void,
) -> exi_status {
    guard(EXI_E_INTERNAL, || {
        // SAFETY: the caller guarantees `g`.
        let (Some(o), Some(write)) = (unsafe { grammar_set(g) }, write) else {
            return EXI_E_ARG;
        };
        match o.set.to_exig() {
            Ok(bytes) => write(user, bytes.as_ptr(), bytes.len()),
            Err(e) => status_of(e.kind()),
        }
    })
}

/// Bytes a digest takes with its NUL: `sha256:`, 64 hex digits, NUL.
pub const EXI_DIGEST_LEN: usize = 72;

/// The set's digest (`sha256:` and 64 lowercase hex digits,
/// NUL-terminated) into `out`, which has room for `EXI_DIGEST_LEN`
/// bytes. Schema-less sets: `EXI_E_ARG`.
///
/// # Safety
///
/// `g` is live; `out` is writable for `EXI_DIGEST_LEN` bytes.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
/// # #[cfg(feature = "exig")] {
/// # let mut b = exi::grammar::GrammarSet::builder();
/// # let empty = b.empty_type(None);
/// # let a = b.element(exi::OwnedName::new("", "a"), empty, false);
/// # b.global(a);
/// # let file = b.build().unwrap().to_exig().unwrap();
///     let mut g = null_mut();
///     assert_eq!(exi_grammar_set_from_exig(file.as_ptr(), file.len(), &mut g), EXI_OK);
///     let mut d = [0 as core::ffi::c_char; EXI_DIGEST_LEN];
///     assert_eq!(exi_grammar_set_digest(g, d.as_mut_ptr()), EXI_OK);
///     let digest = core::ffi::CStr::from_ptr(d.as_ptr()).to_str().unwrap();
///     assert_eq!(digest.len(), EXI_DIGEST_LEN - 1);
///     assert!(digest.starts_with("sha256:"));
///     assert_eq!(exi_grammar_set_digest(g, null_mut()), EXI_E_ARG);
///     exi_grammar_set_release(g);
/// # }
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_grammar_set_digest(
    g: *const exi_grammar_set,
    out: *mut c_char,
) -> exi_status {
    guard(EXI_E_INTERNAL, || {
        // SAFETY: the caller guarantees `g`.
        let Some(o) = (unsafe { grammar_set(g) }) else { return EXI_E_ARG };
        if out.is_null() {
            return EXI_E_ARG;
        }
        match o.set.digest() {
            Ok(d) => {
                // SAFETY: the caller guarantees room for EXI_DIGEST_LEN
                // bytes; d is 71.
                unsafe {
                    core::ptr::copy_nonoverlapping(
                        d.as_ptr(),
                        out.cast::<u8>(),
                        d.len(),
                    );
                    out.add(d.len()).write(0);
                }
                EXI_OK
            }
            Err(e) => status_of(e.kind()),
        }
    })
}
