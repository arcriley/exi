// src/capi/reader.rs
//
// C reader API
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use super::*;

/// A new reader; NULL on a bad config (call nothing else to find out
/// why: check the config with `exi_options_validate`).
///
/// # Safety
///
/// `cfg` points to an `exi_reader_config` of at least `cfg->size` bytes
/// whose pointers are NULL or valid for the reader's life (options and
/// limits are copied).
///
/// ```
/// use exi::capi::*;
/// unsafe {
///     let mut o = core::mem::zeroed::<exi_options>();
///     exi_options_init(&mut o);
///     o.coding = EXI_CODING_BYTE_ALIGNED;
///     let mut cfg = core::mem::zeroed::<exi_reader_config>();
///     cfg.size = core::mem::size_of::<exi_reader_config>() as u32;
///     cfg.options = &o;
///     let r = exi_reader_new(&cfg);
///     assert!(!r.is_null());
///     let input = [0x80u8, 0x01, 0x02, b'a', 0x00];
///     let mut taken = 0;
///     assert_eq!(exi_reader_feed(r, input.as_ptr().cast(), input.len(), EXI_FEED_FINAL, &mut taken), EXI_OK);
///     assert_eq!(taken, 5);
///     let mut ev = core::mem::zeroed::<exi_event>();
///     let mut types = Vec::new();
///     loop {
///         match exi_reader_next(r, &mut ev) {
///             EXI_OK => types.push(ev.r#type),
///             EXI_END => break,
///             s => panic!("{s}"),
///         }
///     }
///     assert_eq!(types, [EXI_EV_SD, EXI_EV_SE, EXI_EV_EE, EXI_EV_ED]);
///     exi_reader_free(r);
///     exi_reader_free(core::ptr::null_mut());                 // no-op
///     cfg.flags = 1 << 1;                                     // not a reader flag
///     assert!(exi_reader_new(&cfg).is_null());
///     cfg.flags = 0;
///     cfg.input_buffer_size = 100;                            // not an allowed size
///     assert!(exi_reader_new(&cfg).is_null());
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_reader_new(
    cfg: *const exi_reader_config,
) -> *mut exi_reader {
    // SAFETY: the caller guarantees the config and its pointers.
    unsafe { new_block(cfg, imp::reader_new) }.cast()
}

/// # Safety
///
/// `r` is NULL or a live reader.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let r = exi_reader_new(&reader_config(&byte));
///     exi_reader_free(r);
///     exi_reader_free(null_mut());                                 // no-op
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_reader_free(r: *mut exi_reader) {
    // SAFETY: the caller guarantees NULL or a live reader.
    if unsafe { reader(r) }.is_some() {
        guard((), || {
            // SAFETY: from Box::into_raw in `exi_reader_new`.
            drop(unsafe { Box::from_raw(r as *mut ReaderObj) })
        });
    }
}

/// Copies as much of `data` as fits into the ring; `*accepted` (may be
/// NULL) gets the count. `EXI_FEED_FINAL` and `EXI_FEED_END_FRAME` take
/// effect only when all `len` octets were taken. `data` may be NULL
/// when `len` is 0, to give flags alone.
///
/// # Safety
///
/// `r` is live; `data` is valid for `len` bytes.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let mut cfg = reader_config(&byte);
///     cfg.input_buffer_size = 64;
///     let r = exi_reader_new(&cfg);
///     let input = [0u8; 100];
///     let mut taken = 0;
///     assert_eq!(exi_reader_feed(r, input.as_ptr().cast(), input.len(), EXI_FEED_FINAL, &mut taken), EXI_OK);
///     assert_eq!(taken, 64);                                       // the ring is full; FINAL not applied
///     assert_eq!(exi_reader_feed(r, null(), 0, 1 << 9, null_mut()), EXI_E_ARG);     // unknown flag
///     exi_reader_free(r);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_reader_feed(
    r: *mut exi_reader,
    data: *const c_void,
    len: usize,
    flags: u32,
    accepted: *mut usize,
) -> exi_status {
    on_reader(r, |o| {
        if o.poisoned {
            return EXI_E_STATE;
        }
        if flags & !(EXI_FEED_FINAL | EXI_FEED_END_FRAME) != 0
            || (data.is_null() && len != 0)
        {
            return EXI_E_ARG;
        }
        let bytes: &[u8] = if len == 0 {
            &[]
        } else {
            // SAFETY: the caller guarantees `data` for `len` bytes.
            unsafe { core::slice::from_raw_parts(data.cast(), len) }
        };
        let n = o.reader.feed(bytes);
        if !accepted.is_null() {
            // SAFETY: the caller guarantees `accepted` is writable.
            unsafe { accepted.write(n) };
        }
        if n == len {
            if flags & EXI_FEED_END_FRAME != 0 {
                o.reader.end_frame();
            }
            if flags & EXI_FEED_FINAL != 0 {
                o.reader.end_input();
            }
        }
        EXI_OK
    })
}

/// Free ring space for reading in place; `*len` gets its size.
///
/// # Safety
///
/// `r` is live; `len` is writable.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let r = exi_reader_new(&reader_config(&byte));
///     let mut room = 0;
///     let buf = exi_reader_buffer(r, &mut room);
///     assert!(room >= 5);
///     let doc = [0x80u8, 0x01, 0x02, b'a', 0x00];                   // <a/>
///     core::ptr::copy_nonoverlapping(doc.as_ptr(), buf, doc.len()); // e.g. read(2) into it
///     assert_eq!(exi_reader_commit(r, doc.len()), EXI_OK);
///     exi_reader_feed(r, null(), 0, EXI_FEED_FINAL, null_mut());
///     let mut ev = core::mem::zeroed::<exi_event>();
///     assert_eq!(exi_reader_next(r, &mut ev), EXI_OK);
///     assert_eq!(ev.r#type, EXI_EV_SD);
///     exi_reader_free(r);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_reader_buffer(
    r: *mut exi_reader,
    len: *mut usize,
) -> *mut u8 {
    guard(core::ptr::null_mut(), || {
        // SAFETY: the caller guarantees a live reader.
        let Some(o) = (unsafe { reader(r) }) else {
            return core::ptr::null_mut();
        };
        let b = o.reader.buffer();
        if !len.is_null() {
            // SAFETY: the caller guarantees `len` is writable.
            unsafe { len.write(b.len()) };
        }
        b.as_mut_ptr()
    })
}

/// # Safety
///
/// `r` is live; `n` is at most the length `exi_reader_buffer` gave.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let r = exi_reader_new(&reader_config(&byte));
///     let mut room = 0;
///     exi_reader_buffer(r, &mut room);
///     assert_eq!(exi_reader_commit(r, room + 1), EXI_E_ARG);       // more than there is room for
///     assert_eq!(exi_reader_commit(r, 0), EXI_OK);
///     exi_reader_free(r);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_reader_commit(
    r: *mut exi_reader,
    n: usize,
) -> exi_status {
    on_reader(r, |o| {
        if o.poisoned {
            return EXI_E_STATE;
        }
        if n > o.reader.buffer().len() {
            return EXI_E_ARG;
        }
        o.reader.commit(n);
        EXI_OK
    })
}

/// `EXI_OK` with `*out` filled, `EXI_NEED_INPUT`, `EXI_END`, or an
/// error.
///
/// # Safety
///
/// `r` is live; `out` is writable.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let r = exi_reader_new(&reader_config(&byte));
///     let mut ev = core::mem::zeroed::<exi_event>();
///     assert_eq!(exi_reader_next(r, &mut ev), EXI_NEED_INPUT);
///     let doc = [0x80u8, 0x01, 0x02, b'a', 0x00];
///     exi_reader_feed(r, doc.as_ptr().cast(), doc.len(), EXI_FEED_FINAL, null_mut());
///     assert_eq!(exi_reader_next(r, &mut ev), EXI_OK);             // SD
///     assert_eq!(exi_reader_next(r, &mut ev), EXI_OK);
///     assert_eq!((ev.r#type, ev.depth), (EXI_EV_SE, 1));
///     let local = core::slice::from_raw_parts(ev.name.local.ptr.cast::<u8>(), ev.name.local.len + 1);
///     assert_eq!(local, b"a\0");                                   // NUL-terminated too
///     assert_eq!(exi_reader_next(r, null_mut()), EXI_E_ARG);
///     exi_reader_free(r);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_reader_next(
    r: *mut exi_reader,
    out: *mut exi_event,
) -> exi_status {
    if out.is_null() {
        return EXI_E_ARG;
    }
    on_reader(r, |o| {
        // SAFETY: the caller guarantees `out` is writable.
        o.next(unsafe { &mut *out })
    })
}

/// Decodes the rest of the current element without returning its
/// events (`Reader::skip_element`): `EXI_OK` once its end is read,
/// `EXI_NEED_INPUT` to be called again after more input. A call to
/// `exi_reader_next` in between gives up the skip. `EXI_E_STATE` outside
/// an element, and for XML text readers.
///
/// # Safety
///
/// `r` is live.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// use exi::{Coding, EventSink, Header, Options, Writer, WriterConfig};
/// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// # let set = GrammarSet::schemaless();
/// # let grammars = set.attach(&strings)?;
/// let o = Options::builder().coding(Coding::ByteAligned).build()?;
/// let cfg = WriterConfig::new(o, &grammars).header(Header::Bare { cookie: false });
/// let mut w = Writer::new(Vec::new(), cfg)?;
/// w.start_element("r")?;                                       // <r><a>x</a><b/></r>
/// w.start_element("a")?;
/// w.text("x")?;
/// w.end_element()?;
/// w.start_element("b")?;
/// w.end_element()?;
/// w.end_element()?;
/// w.end_document()?;
/// let doc = w.into_sink();
/// unsafe {
///     let r = exi_reader_new(&reader_config(&byte));
///     exi_reader_feed(r, doc.as_ptr().cast(), doc.len(), EXI_FEED_FINAL, null_mut());
///     let mut ev = core::mem::zeroed::<exi_event>();
///     assert_eq!(exi_reader_skip_element(r), EXI_E_STATE);         // not in an element
///     for _ in 0..3 { exi_reader_next(r, &mut ev); }               // SD, SE(r), SE(a)
///     assert_eq!(exi_reader_skip_element(r), EXI_OK);              // past EE(a)
///     exi_reader_next(r, &mut ev);
///     assert_eq!((ev.r#type, *ev.name.local.ptr as u8), (EXI_EV_SE, b'b'));
///     exi_reader_free(r);
/// }
/// # Ok::<(), exi::Error>(())
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_reader_skip_element(
    r: *mut exi_reader,
) -> exi_status {
    on_reader(r, |o| o.skip_element())
}

/// Starts a new stream with the same configuration, keeping the input
/// buffer and other allocations; clears an error. `EXI_E_STATE` for XML
/// text readers.
///
/// # Safety
///
/// `r` is live.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let r = exi_reader_new(&reader_config(&byte));
///     let mut ev = core::mem::zeroed::<exi_event>();
///     exi_reader_feed(r, [0x80u8, 0x04].as_ptr().cast(), 2, EXI_FEED_FINAL, null_mut());
///     exi_reader_next(r, &mut ev);
///     assert_eq!(exi_reader_next(r, &mut ev), EXI_E_GRAMMAR);
///     assert_eq!(exi_reader_reset(r), EXI_OK);
///     let a = [0x80u8, 0x01, 0x02, b'a', 0x00];
///     exi_reader_feed(r, a.as_ptr().cast(), a.len(), EXI_FEED_FINAL, null_mut());
///     let mut n = 0;
///     while exi_reader_next(r, &mut ev) == EXI_OK { n += 1; }
///     assert_eq!(n, 4);                                            // SD SE EE ED
///     exi_reader_free(r);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_reader_reset(r: *mut exi_reader) -> exi_status {
    on_reader(r, |o| o.reset())
}

/// The stream's options once the header is read, else NULL. Valid while
/// the reader lives; with `EXI_SEQ_STREAMS`, a later stream's header
/// changes what it holds. The C form is made on the first call and
/// kept, so the reader is not `const` here.
///
/// # Safety
///
/// `r` is live.
///
/// ```
/// # #[cfg(feature = "exig")] {
/// use exi::capi::*;
/// use exi::{Coding, EventSink, OwnedName, Options, SchemaId, Writer, WriterConfig};
/// use exi::grammar::GrammarSet;
/// # use exi::strings::{GlobalConfig, GlobalStrings};
/// let mut b = GrammarSet::builder();
/// let empty = b.empty_type(None);
/// let a = b.element(OwnedName::new("", "a"), empty, false);
/// b.global(a);
/// let set = b.build()?;
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// let grammars = set.attach(&strings)?;
/// // Two streams back to back, the second with a schemaId.
/// let mut input = Vec::new();
/// for id in [SchemaId::Absent, SchemaId::Id("urn:a".into())] {
///     let o = Options::builder().coding(Coding::ByteAligned).schema_id(id).build()?;
///     let mut w = Writer::new(Vec::new(), WriterConfig::new(o, &grammars))?;
///     w.start_element("a")?;
///     w.end_element()?;
///     w.end_document()?;
///     input.extend(w.into_sink());
/// }
/// unsafe {
///     let mut cfg = core::mem::zeroed::<exi_reader_config>();
///     cfg.size = core::mem::size_of::<exi_reader_config>() as u32;
///     cfg.sequence = EXI_SEQ_STREAMS;
///     let exig = set.to_exig()?;
///     assert_eq!(exi_grammar_set_from_exig(exig.as_ptr(), exig.len(), &mut cfg.grammars), EXI_OK);
///     let r = exi_reader_new(&cfg);
///     assert!(exi_reader_options(r).is_null());               // no header read yet
///     exi_reader_feed(r, input.as_ptr().cast(), input.len(), EXI_FEED_FINAL, core::ptr::null_mut());
///     let mut ev = core::mem::zeroed::<exi_event>();
///     let mut kinds = Vec::new();
///     loop {
///         match exi_reader_next(r, &mut ev) {
///             EXI_OK if ev.r#type == EXI_EV_SD => kinds.push((*exi_reader_options(r)).schema_id_kind),
///             EXI_OK => {}
///             s => { assert_eq!(s, EXI_END); break }
///         }
///     }
///     assert_eq!(kinds, [EXI_SCHEMA_ID_ABSENT, EXI_SCHEMA_ID_VALUE]);
///     let id = (*exi_reader_options(r)).schema_id;
///     assert_eq!(core::slice::from_raw_parts(id.ptr.cast::<u8>(), id.len + 1), b"urn:a\0");
///     exi_reader_free(r);
///     exi_grammar_set_release(cfg.grammars);
/// }
/// # }
/// # Ok::<(), exi::Error>(())
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_reader_options(
    r: *mut exi_reader,
) -> *const exi_options {
    guard(core::ptr::null(), || {
        // SAFETY: the caller guarantees a live reader.
        let Some(o) = (unsafe { reader(r) }) else {
            return core::ptr::null();
        };
        let Some(now) = o.reader.options() else { return core::ptr::null() };
        if o.options.as_ref().is_none_or(|(was, _)| was != now) {
            let c = options_to(now, &mut o.options_keep);
            o.options = Some((now.clone(), c));
        }
        o.options.as_ref().map_or(core::ptr::null(), |(_, c)| c as *const _)
    })
}

/// The last error: its status; `*msg`, `*byte_offset`, `*event_index`
/// when not NULL.
///
/// # Safety
///
/// `r` is live; out pointers are NULL or writable.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let r = exi_reader_new(&reader_config(&byte));
///     assert_eq!(exi_reader_error(r, null_mut(), null_mut(), null_mut()), EXI_OK);  // none yet
///     exi_reader_feed(r, [0x80u8, 0x04].as_ptr().cast(), 2, EXI_FEED_FINAL, null_mut());
///     let mut ev = core::mem::zeroed::<exi_event>();
///     exi_reader_next(r, &mut ev);                                 // SD
///     assert_eq!(exi_reader_next(r, &mut ev), EXI_E_GRAMMAR);      // a URI that does not exist
///     let (mut msg, mut byte_offset, mut event) = (null(), 0, 0);
///     assert_eq!(exi_reader_error(r, &mut msg, &mut byte_offset, &mut event), EXI_E_GRAMMAR);
///     assert!(!core::ffi::CStr::from_ptr(msg).to_bytes().is_empty());
///     assert_eq!(byte_offset, 1);
///     exi_reader_free(r);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_reader_error(
    r: *const exi_reader,
    msg: *mut *const c_char,
    byte_offset: *mut u64,
    event_index: *mut u64,
) -> exi_status {
    guard(EXI_E_INTERNAL, || {
        // SAFETY: the caller guarantees a live reader.
        let Some(o) = (unsafe { reader(r as *mut exi_reader) }) else {
            return EXI_E_ARG;
        };
        let Some(e) = &o.last else { return EXI_OK };
        // SAFETY: the caller guarantees the outputs are NULL or
        // writable.
        unsafe {
            if !msg.is_null() {
                msg.write(o.last_msg.as_ptr());
            }
            if !byte_offset.is_null() {
                byte_offset.write(e.position().byte);
            }
            if !event_index.is_null() {
                event_index.write(e.position().event);
            }
        }
        status_of(e.kind())
    })
}

/// Runs the handlers (see the module documentation).
///
/// # Safety
///
/// `r` is live; `h` points to an `exi_handlers` of at least `h->size`
/// bytes.
///
/// ```
/// use exi::capi::*;
/// extern "C" fn stop(_: *mut core::ffi::c_void, _: *const exi_name) -> core::ffi::c_int { 1 }
/// unsafe {
///     let mut cfg = core::mem::zeroed::<exi_reader_config>();
///     cfg.size = core::mem::size_of::<exi_reader_config>() as u32;
///     cfg.format = EXI_FORMAT_XML;
///     let r = exi_reader_new(&cfg);
///     exi_reader_feed(r, b"<a/>".as_ptr().cast(), 4, EXI_FEED_FINAL, core::ptr::null_mut());
///     let mut h = core::mem::zeroed::<exi_handlers>();
///     h.size = core::mem::size_of::<exi_handlers>() as u32;
///     h.start_element = Some(stop);
///     assert_eq!(exi_reader_run(r, &h, core::ptr::null_mut()), EXI_E_ABORTED);
///     let mut ev = core::mem::zeroed::<exi_event>();
///     assert_eq!(exi_reader_next(r, &mut ev), EXI_E_STATE);    // poisoned
///     exi_reader_free(r);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_reader_run(
    r: *mut exi_reader,
    h: *const exi_handlers,
    user: *mut c_void,
) -> exi_status {
    // SAFETY: the caller guarantees the handlers.
    let Some(h) = (unsafe { read_sized(h) }) else { return EXI_E_ARG };
    on_reader(r, |o| {
        loop {
            // SAFETY: plain data; zero is valid.
            let mut ev: exi_event = unsafe { core::mem::zeroed() };
            match o.next(&mut ev) {
                EXI_OK => {}
                s => return s,
            }
            let v = &ev.value;
            let rc = match ev.r#type {
                EXI_EV_SD => h.start_document.map(|f| f(user)),
                EXI_EV_ED => h.end_document.map(|f| f(user)),
                EXI_EV_SE => h.start_element.map(|f| f(user, &ev.name)),
                EXI_EV_EE => h.end_element.map(|f| f(user, &ev.name)),
                EXI_EV_AT => h.attribute.map(|f| f(user, &ev.name, v)),
                EXI_EV_CH => h.characters.map(|f| f(user, v)),
                EXI_EV_NS => h.namespace_decl.map(|f| f(user, ev.ns)),
                EXI_EV_CM => h.comment.map(|f| f(user, v.text)),
                EXI_EV_PI => h
                    .processing_instruction
                    .map(|f| f(user, ev.name.local, v.text)),
                EXI_EV_DT => h.doctype.map(|f| {
                    f(user, ev.name.local, ev.pubid, ev.sysid, v.text)
                }),
                EXI_EV_ER => {
                    h.entity_reference.map(|f| f(user, ev.name.local))
                }
                EXI_EV_SC => h.self_contained.map(|f| f(user)),
                _ => None,
            };
            if rc.is_some_and(|c| c != 0) {
                return o.fail(crate::Error::new(
                    crate::ErrorKind::Aborted,
                    "a handler stopped the run",
                ));
            }
        }
    })
}
