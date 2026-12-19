// src/capi/writer.rs
//
// C writer API
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use super::*;

/// A new writer; NULL on a bad config.
///
/// # Safety
///
/// As `exi_reader_new`, for `exi_writer_config`.
///
/// ```
/// use exi::capi::*;
/// unsafe {
///     let mut o = core::mem::zeroed::<exi_options>();
///     exi_options_init(&mut o);
///     o.coding = EXI_CODING_BYTE_ALIGNED;
///     let mut cfg = core::mem::zeroed::<exi_writer_config>();
///     cfg.size = core::mem::size_of::<exi_writer_config>() as u32;
///     cfg.options = &o;
///     cfg.header = EXI_HDR_NO_OPTIONS;
///     let w = exi_writer_new(&cfg);
///     let s = |t: &str| exi_str { ptr: t.as_ptr().cast(), len: t.len() };
///     assert_eq!(exi_writer_start_element(w, s(""), s("a")), EXI_OK);
///     assert_eq!(exi_writer_end_element(w), EXI_OK);
///     assert_eq!(exi_writer_end_document(w), EXI_OK);
///     let (mut p, mut n) = (core::ptr::null(), 0);
///     assert_eq!(exi_writer_take(w, &mut p, &mut n), EXI_OK);
///     assert_eq!(core::slice::from_raw_parts(p, n), [0x80, 0x01, 0x02, b'a', 0x00]);
///     assert_eq!(exi_writer_end_element(w), EXI_E_STATE);
///     exi_writer_free(w);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_writer_new(
    cfg: *const exi_writer_config,
) -> *mut exi_writer {
    // SAFETY: the caller guarantees the config and its pointers.
    unsafe { new_block(cfg, imp::writer_new) }.cast()
}

/// # Safety
///
/// `w` is NULL or a live writer.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let w = exi_writer_new(&writer_config(&byte));
///     exi_writer_free(w);
///     exi_writer_free(null_mut());                                 // no-op
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_writer_free(w: *mut exi_writer) {
    // SAFETY: the caller guarantees NULL or a live writer.
    if unsafe { writer(w) }.is_some() {
        guard((), || {
            // SAFETY: from Box::into_raw in `exi_writer_new`.
            drop(unsafe { Box::from_raw(w as *mut WriterObj) })
        });
    }
}

/// Any event, as the reader returns them.
///
/// # Safety
///
/// `w` is live; `ev` points to a filled `exi_event`.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let mut cfg = writer_config(&byte);
///     cfg.flags = 1 << 30;                                    // not a writer flag
///     assert!(exi_writer_new(&cfg).is_null());
///     cfg.flags = 0;
///     let w = exi_writer_new(&cfg);
///     let s = |t: &str| exi_str { ptr: t.as_ptr().cast(), len: t.len() };
///     assert_eq!(exi_writer_start_element(w, s(""), s("at")), EXI_OK);
///     let mut ev = core::mem::zeroed::<exi_event>();
///     ev.r#type = EXI_EV_CH;
///     ev.value.r#type = EXI_V_DATETIME;
///     ev.value.u.datetime.kind = EXI_DATETIME_DATE;
///     ev.value.u.datetime.year = 2026;
///     ev.value.u.datetime.month = 11;
///     ev.value.u.datetime.day = 25;
///     assert_eq!(exi_writer_event(w, &ev), EXI_OK);
///     ev.value.u.datetime.has_tz = 1;
///     ev.value.u.datetime.tz_minutes = 1 << 20;               // beyond any zone
///     assert_eq!(exi_writer_event(w, &ev), EXI_E_ARG);
///     exi_writer_free(w);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_writer_event(
    w: *mut exi_writer,
    ev: *const exi_event,
) -> exi_status {
    if ev.is_null() {
        return EXI_E_ARG;
    }
    on_writer(w, |o| {
        // SAFETY: the caller guarantees a filled event.
        let ev = unsafe { &*ev };
        let mut status = EXI_E_ARG;
        // SAFETY: as above.
        let done =
            unsafe { with_event(ev, |e| status = o.run(|w| w.event(e))) };
        if done.is_none() { EXI_E_ARG } else { status }
    })
}

/// # Safety
///
/// `w` is live; the strings are valid.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let mut cfg = writer_config(&byte);
///     cfg.format = EXI_FORMAT_XML;
///     let w = exi_writer_new(&cfg);
///     let xml = |w| { let (mut p, mut n) = (null(), 0); assert_eq!(exi_writer_take(w, &mut p, &mut n), EXI_OK); String::from_utf8(core::slice::from_raw_parts(p, n).to_vec()).unwrap() };
///     assert_eq!(exi_writer_start_element(w, s("urn:x"), s("a")), EXI_OK);
///     assert_eq!(exi_writer_end_element(w), EXI_OK);
///     assert_eq!(exi_writer_end_document(w), EXI_OK);
///     assert_eq!(xml(w), "<a xmlns=\"urn:x\"/>");
///     assert_eq!(exi_writer_start_element(w, s(""), exi_str { ptr: null(), len: 1 }), EXI_E_ARG);
///     exi_writer_free(w);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_writer_start_element(
    w: *mut exi_writer,
    uri: exi_str,
    local: exi_str,
) -> exi_status {
    on_writer(w, |o| {
        // SAFETY: the caller guarantees the strings.
        let (Some(u), Some(l)) =
            (unsafe { str_of(uri) }, unsafe { str_of(local) })
        else {
            return EXI_E_ARG;
        };
        o.run(|w| w.event(&crate::Event::StartElement(crate::Name::new(u, l))))
    })
}

/// # Safety
///
/// `w` is live; the strings are valid.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let mut cfg = writer_config(&byte);
///     cfg.format = EXI_FORMAT_XML;
///     let w = exi_writer_new(&cfg);
///     let xml = |w| { let (mut p, mut n) = (null(), 0); assert_eq!(exi_writer_take(w, &mut p, &mut n), EXI_OK); String::from_utf8(core::slice::from_raw_parts(p, n).to_vec()).unwrap() };
///     exi_writer_start_element(w, s(""), s("a"));
///     assert_eq!(exi_writer_attribute(w, s(""), s("k"), s("1 < 2")), EXI_OK);
///     exi_writer_end_element(w);
///     exi_writer_end_document(w);
///     assert_eq!(xml(w), "<a k=\"1 &lt; 2\"/>");
///     exi_writer_free(w);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_writer_attribute(
    w: *mut exi_writer,
    uri: exi_str,
    local: exi_str,
    text: exi_str,
) -> exi_status {
    on_writer(w, |o| {
        // SAFETY: the caller guarantees the strings.
        let (Some(u), Some(l), Some(t)) =
            (unsafe { str_of(uri) }, unsafe { str_of(local) }, unsafe {
                str_of(text)
            })
        else {
            return EXI_E_ARG;
        };
        o.run(|w| {
            w.event(&crate::Event::Attribute(
                crate::Name::new(u, l),
                crate::Value::Str(t),
            ))
        })
    })
}

/// # Safety
///
/// `w` is live; `text` is valid.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let mut cfg = writer_config(&byte);
///     cfg.format = EXI_FORMAT_XML;
///     let w = exi_writer_new(&cfg);
///     let xml = |w| { let (mut p, mut n) = (null(), 0); assert_eq!(exi_writer_take(w, &mut p, &mut n), EXI_OK); String::from_utf8(core::slice::from_raw_parts(p, n).to_vec()).unwrap() };
///     exi_writer_start_element(w, s(""), s("a"));
///     assert_eq!(exi_writer_text(w, s("x & y")), EXI_OK);
///     exi_writer_end_element(w);
///     exi_writer_end_document(w);
///     assert_eq!(xml(w), "<a>x &amp; y</a>");
///     exi_writer_free(w);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_writer_text(
    w: *mut exi_writer,
    text: exi_str,
) -> exi_status {
    on_writer(w, |o| {
        // SAFETY: the caller guarantees the string.
        let Some(t) = (unsafe { str_of(text) }) else { return EXI_E_ARG };
        o.run(|w| w.event(&crate::Event::Characters(crate::Value::Str(t))))
    })
}

/// # Safety
///
/// `w` is live.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let w = exi_writer_new(&writer_config(&byte));
///     assert_eq!(exi_writer_end_element(w), EXI_E_STATE);          // nothing open
///     assert_eq!(exi_writer_start_element(w, s(""), s("a")), EXI_E_STATE);   // poisoned
///     exi_writer_free(w);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_writer_end_element(
    w: *mut exi_writer,
) -> exi_status {
    on_writer(w, |o| {
        o.run(|w| w.event(&crate::Event::EndElement(crate::Name::local(""))))
    })
}

/// ED, padding, flush.
///
/// # Safety
///
/// `w` is live.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let w = exi_writer_new(&writer_config(&byte));
///     exi_writer_start_element(w, s(""), s("a"));
///     assert_eq!(exi_writer_end_document(w), EXI_E_STATE);         // <a> is still open
///     exi_writer_free(w);
///     let w = exi_writer_new(&writer_config(&byte));
///     exi_writer_start_element(w, s(""), s("a"));
///     exi_writer_end_element(w);
///     assert_eq!(exi_writer_end_document(w), EXI_OK);
///     let (mut p, mut n) = (null(), 0);
///     exi_writer_take(w, &mut p, &mut n);
///     assert_eq!(core::slice::from_raw_parts(p, n), [0x80, 0x01, 0x02, b'a', 0x00]);
///     exi_writer_free(w);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_writer_end_document(
    w: *mut exi_writer,
) -> exi_status {
    on_writer(w, |o| o.run(|w| w.event(&crate::Event::EndDocument)))
}

/// `*pending_bits` (may be NULL) gets the bits not yet written (0 when
/// byte-aligned).
///
/// # Safety
///
/// `w` is live.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let mut pending = 0;
///     #[cfg(feature = "bit-packed")]
///     {
///         let mut bits = byte;
///         bits.coding = EXI_CODING_BIT_PACKED;
///         let w = exi_writer_new(&writer_config(&bits));
///         exi_writer_start_element(w, s(""), s("a"));
///         assert_eq!(exi_writer_flush(w, &mut pending), EXI_OK);
///         assert!(pending > 0 && pending < 8); // mid-octet
///         exi_writer_free(w);
///     }
///     let b = exi_writer_new(&writer_config(&byte));
///     exi_writer_start_element(b, s(""), s("a"));
///     assert_eq!(exi_writer_flush(b, &mut pending), EXI_OK);
///     assert_eq!(pending, 0);                                      // byte-aligned
///     exi_writer_free(b);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_writer_flush(
    w: *mut exi_writer,
    pending_bits: *mut u32,
) -> exi_status {
    on_writer(w, |o| {
        let mut bits = 0;
        let s = o.run(|w| match w {
            AnyWriter::Exi(x) => x.flush().map(|b| bits = b as u32),
            AnyWriter::Xml(_) => Ok(()),
        });
        if !pending_bits.is_null() {
            // SAFETY: the caller guarantees `pending_bits` is writable.
            unsafe { pending_bits.write(bits) };
        }
        s
    })
}

/// `EXI_SEQ_FRAMES`: after a top-level element ends, the octets since
/// the previous frame. Valid until the next call on the writer.
///
/// # Safety
///
/// `w` is live; `data` and `len` are writable.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let mut frag = byte;
///     frag.flags = EXI_OPT_FRAGMENT;
///     let mut cfg = writer_config(&frag);
///     cfg.sequence = EXI_SEQ_FRAMES;
///     let w = exi_writer_new(&cfg);
///     let (mut p, mut n) = (null(), 0);
///     exi_writer_start_element(w, s(""), s("m"));
///     assert_eq!(exi_writer_end_frame(w, &mut p, &mut n), EXI_E_STATE);    // <m> is open
///     exi_writer_free(w);
///     let w = exi_writer_new(&cfg);
///     for expect in [&[0x80u8, 0x00, 0x01, 0x02, b'm', 0x00][..], &[0x00, 0x00]] {
///         exi_writer_start_element(w, s(""), s("m"));
///         exi_writer_end_element(w);
///         assert_eq!(exi_writer_end_frame(w, &mut p, &mut n), EXI_OK);
///         assert_eq!(core::slice::from_raw_parts(p, n), expect);
///     }
///     exi_writer_free(w);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_writer_end_frame(
    w: *mut exi_writer,
    data: *mut *const u8,
    len: *mut usize,
) -> exi_status {
    if data.is_null() || len.is_null() {
        return EXI_E_ARG;
    }
    on_writer(w, |o| {
        let mut out: (*const u8, usize) = (core::ptr::null(), 0);
        let s = o.run(|w| match w {
            AnyWriter::Exi(x) => {
                x.end_frame().map(|f| out = (f.as_ptr(), f.len()))
            }
            AnyWriter::Xml(_) => Err(crate::Error::new(
                crate::ErrorKind::State,
                "frames are EXI only",
            )),
        });
        // SAFETY: the caller guarantees writable outputs.
        unsafe {
            data.write(out.0);
            len.write(out.1);
        }
        s
    })
}

/// Starts a new stream with the same configuration, keeping
/// allocations; clears an error. Output not yet taken is dropped.
/// `EXI_E_STATE` for XML text writers.
///
/// # Safety
///
/// `w` is live.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let w = exi_writer_new(&writer_config(&byte));
///     let write = |w| {
///         exi_writer_start_element(w, s(""), s("a"));
///         exi_writer_end_element(w);
///         exi_writer_end_document(w);
///         let (mut p, mut n) = (null(), 0);
///         exi_writer_take(w, &mut p, &mut n);
///         core::slice::from_raw_parts(p, n).to_vec()
///     };
///     let first = write(w);
///     assert_eq!(exi_writer_end_document(w), EXI_E_STATE);       // ended
///     assert_eq!(exi_writer_reset(w), EXI_OK);
///     assert_eq!(write(w), first);
///     exi_writer_free(w);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_writer_reset(w: *mut exi_writer) -> exi_status {
    on_writer(w, |o| o.reset())
}

/// With `write` NULL: the output accumulated so far, valid until the
/// next call; the buffer is emptied.
///
/// # Safety
///
/// `w` is live; `data` and `len` are writable.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     extern "C" fn sink(_: *mut core::ffi::c_void, _: *const u8, _: usize) -> exi_status { EXI_OK }
///     let mut cfg = writer_config(&byte);
///     cfg.write = Some(sink);
///     let w = exi_writer_new(&cfg);
///     let (mut p, mut n) = (null(), 0);
///     assert_eq!(exi_writer_take(w, &mut p, &mut n), EXI_E_STATE); // output goes to `sink`
///     exi_writer_free(w);
///     let w = exi_writer_new(&writer_config(&byte));
///     exi_writer_start_element(w, s(""), s("a"));
///     exi_writer_flush(w, null_mut());
///     assert_eq!(exi_writer_take(w, &mut p, &mut n), EXI_OK);
///     assert_eq!(n, 4);                                            // header and SE(a)
///     assert_eq!(exi_writer_take(w, &mut p, &mut n), EXI_OK);
///     assert_eq!(n, 0);                                            // emptied
///     exi_writer_free(w);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_writer_take(
    w: *mut exi_writer,
    data: *mut *const u8,
    len: *mut usize,
) -> exi_status {
    if data.is_null() || len.is_null() {
        return EXI_E_ARG;
    }
    on_writer(w, |o| {
        let WriterObj { writer, taken, .. } = o;
        match writer.sink() {
            CSink::Buffer(v) => {
                taken.clear();
                core::mem::swap(taken, v);
            }
            CSink::Callback(..) => return EXI_E_STATE,
        }
        // SAFETY: the caller guarantees writable outputs.
        unsafe {
            data.write(taken.as_ptr());
            len.write(taken.len());
        }
        EXI_OK
    })
}

/// The last error's status and message.
///
/// # Safety
///
/// `w` is live; `msg` is NULL or writable.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let w = exi_writer_new(&writer_config(&byte));
///     assert_eq!(exi_writer_error(w, null_mut()), EXI_OK);         // none yet
///     exi_writer_end_element(w);
///     let mut msg = null();
///     assert_eq!(exi_writer_error(w, &mut msg), EXI_E_STATE);
///     assert!(!core::ffi::CStr::from_ptr(msg).to_bytes().is_empty());
///     exi_writer_free(w);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_writer_error(
    w: *const exi_writer,
    msg: *mut *const c_char,
) -> exi_status {
    guard(EXI_E_INTERNAL, || {
        // SAFETY: the caller guarantees a live writer.
        let Some(o) = (unsafe { writer(w as *mut exi_writer) }) else {
            return EXI_E_ARG;
        };
        let Some(e) = &o.last else { return EXI_OK };
        if !msg.is_null() {
            // SAFETY: the caller guarantees `msg` is writable.
            unsafe { msg.write(o.last_msg.as_ptr()) };
        }
        status_of(e.kind())
    })
}
