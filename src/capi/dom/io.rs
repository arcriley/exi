// src/capi/dom/io.rs
//
// Reading and writing C DOM trees
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use super::document::strings_of;
use super::*;

fn read_xml(bytes: &[u8], url: Option<&str>, options: c_int) -> exiDocPtr {
    let s = default_strings();
    let b = DocumentBuilder::new(s)
        .ignore_blanks(options & EXI_PARSE_NOBLANKS != 0);
    match Document::parse_xml_with(s, bytes, b) {
        Ok(mut d) => {
            if let Some(u) = url {
                d.set_url(u);
            }
            d.into_raw()
        }
        Err(_) => ptr::null_mut(),
    }
}

/// `xmlReadMemory`: XML text. `options`: `EXI_PARSE_NOBLANKS`; others
/// are ignored.
///
/// # Safety
///
/// `buffer` valid for `size` bytes; `URL` NULL or NUL-terminated.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let xml = b"<a> <b/> </a>";
///     let d = exiReadMemory(xml.as_ptr().cast(), xml.len() as _, c"mem:a".as_ptr(), null(), EXI_PARSE_NOBLANKS);
///     let a = exiDocGetRootElement(d);
///     assert_eq!(name((*a).children), "b");                        // no blank text
///     assert_eq!(core::ffi::CStr::from_ptr((*d).URL.cast()).to_str().unwrap(), "mem:a");
///     assert!(exiReadMemory(b"<a>".as_ptr().cast(), 3, null(), null(), 0).is_null());   // not well-formed
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiReadMemory(
    buffer: *const c_char,
    size: c_int,
    URL: *const c_char,
    _encoding: *const c_char,
    options: c_int,
) -> exiDocPtr {
    guard(ptr::null_mut(), || {
        if buffer.is_null() || size < 0 {
            return ptr::null_mut();
        }
        // SAFETY: the caller's contract.
        let bytes = unsafe {
            core::slice::from_raw_parts(buffer as *const u8, size as usize)
        };
        // SAFETY: as above.
        read_xml(bytes, unsafe { cs(URL as *const exiChar) }, options)
    })
}

/// `xmlReadDoc`: a NUL-terminated document.
///
/// # Safety
///
/// `cur` NUL-terminated; `URL` NULL or NUL-terminated.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiReadDoc(s!("<a> <b/></a>"), null(), null(), 0);
///     assert_eq!(exiIsBlankNode((*exiDocGetRootElement(d)).children), 1);   // blanks kept
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiReadDoc(
    cur: *const exiChar,
    URL: *const c_char,
    _encoding: *const c_char,
    options: c_int,
) -> exiDocPtr {
    guard(ptr::null_mut(), || {
        if cur.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: the caller's contract.
        let bytes =
            unsafe { core::ffi::CStr::from_ptr(cur.cast()).to_bytes() };
        // SAFETY: as above.
        read_xml(bytes, unsafe { cs(URL as *const exiChar) }, options)
    })
}

/// `xmlReadFile`.
///
/// # Safety
///
/// `filename` NUL-terminated.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let path = std::env::temp_dir().join(format!("exi-read-file-{}.xml", std::process::id()));
///     std::fs::write(&path, "<a/>").unwrap();
///     let p = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
///     let d = exiReadFile(p.as_ptr(), null(), 0);
///     assert_eq!(name(exiDocGetRootElement(d)), "a");
///     exiFreeDoc(d);
///     std::fs::remove_file(&path).unwrap();
///     assert!(exiReadFile(p.as_ptr(), null(), 0).is_null());       // gone
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiReadFile(
    filename: *const c_char,
    _encoding: *const c_char,
    options: c_int,
) -> exiDocPtr {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        let Some(f) = (unsafe { cs(filename as *const exiChar) }) else {
            return ptr::null_mut();
        };
        match std::fs::read(f) {
            Ok(b) => read_xml(&b, Some(f), options),
            Err(_) => ptr::null_mut(),
        }
    })
}

/// `xmlParseMemory`.
///
/// # Safety
///
/// `buffer` valid for `size` bytes.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let xml = b"<a/>trailing";
///     assert!(exiParseMemory(xml.as_ptr().cast(), xml.len() as _).is_null());
///     let d = exiParseMemory(xml.as_ptr().cast(), 4);              // the first 4 octets
///     assert_eq!(name(exiDocGetRootElement(d)), "a");
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiParseMemory(
    buffer: *const c_char,
    size: c_int,
) -> exiDocPtr {
    // SAFETY: the caller's contract.
    unsafe { exiReadMemory(buffer, size, ptr::null(), ptr::null(), 0) }
}

/// `xmlParseDoc`.
///
/// # Safety
///
/// `cur` NUL-terminated.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a><b/></a>"));
///     assert_eq!(kids(exiDocGetRootElement(d)), ["b"]);
///     assert!(exiParseDoc(null()).is_null());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiParseDoc(cur: *const exiChar) -> exiDocPtr {
    // SAFETY: the caller's contract.
    unsafe { exiReadDoc(cur, ptr::null(), ptr::null(), 0) }
}

/// `xmlParseFile`.
///
/// # Safety
///
/// `filename` NUL-terminated.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let path = std::env::temp_dir().join(format!("exi-parse-file-{}.xml", std::process::id()));
///     std::fs::write(&path, "<a><b/></a>").unwrap();
///     let p = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
///     let d = exiParseFile(p.as_ptr());
///     assert_eq!(kids(exiDocGetRootElement(d)), ["b"]);
///     exiFreeDoc(d);
///     std::fs::remove_file(&path).unwrap();
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiParseFile(filename: *const c_char) -> exiDocPtr {
    // SAFETY: the caller's contract.
    unsafe { exiReadFile(filename, ptr::null(), 0) }
}

/// A document from every event of a layer 1 reader: EXI, or XML text
/// with `EXI_FORMAT_XML`. The reader must have all its input
/// (`EXI_FEED_FINAL`). Names go in `strings` (NULL: the thread's
/// tables); give the reader's own `exi_strings` for name ids that match
/// the reader's. NULL on error: `exi_reader_error` tells why.
///
/// # Safety
///
/// `r` is live; `strings` NULL or live and outliving the document.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     use exi::capi::*;
///     let mut cfg = core::mem::zeroed::<exi_reader_config>();
///     cfg.size = core::mem::size_of::<exi_reader_config>() as u32;
///     cfg.format = EXI_FORMAT_XML;                                 // or EXI
///     let r = exi_reader_new(&cfg);
///     let xml = b"<a><b/></a>";
///     exi_reader_feed(r, xml.as_ptr().cast(), xml.len(), EXI_FEED_FINAL, null_mut());
///     let d = exiDocReadFrom(r, null_mut());
///     assert_eq!(kids(exiDocGetRootElement(d)), ["b"]);
///     exiFreeDoc(d);
///     exi_reader_free(r);
///     // Without all its input, the reader cannot give a whole document.
///     let r = exi_reader_new(&cfg);
///     exi_reader_feed(r, xml.as_ptr().cast(), 4, 0, null_mut());
///     assert!(exiDocReadFrom(r, null_mut()).is_null());
///     assert_eq!(exi_reader_error(r, null_mut(), null_mut(), null_mut()), EXI_E_TRUNCATED);
///     exi_reader_free(r);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiDocReadFrom(
    r: *mut exi_reader,
    strings: *mut exi_strings,
) -> exiDocPtr {
    guard(ptr::null_mut(), || {
        // SAFETY: the caller's contract.
        let Some(o) = (unsafe { crate::capi::reader(r) }) else {
            return ptr::null_mut();
        };
        if o.poisoned {
            return ptr::null_mut();
        }
        let s = if strings.is_null() {
            default_strings()
        } else {
            // SAFETY: the caller's contract.
            match unsafe { strings_of(strings) } {
                Some(s) => s,
                None => return ptr::null_mut(),
            }
        };
        let mut b = DocumentBuilder::new(s);
        let res: Result<()> = (|| loop {
            match o.reader.next()? {
                Step::Event(e, m) => b.event_at(&e, Some(&m))?,
                Step::NeedInput => {
                    return Err(Error::new(
                        crate::ErrorKind::Truncated,
                        "the reader needs more input",
                    ));
                }
                Step::End => return Ok(()),
            }
        })();
        match res.and_then(|()| b.finish()) {
            Ok(d) => d.into_raw(),
            Err(e) => {
                o.fail(e);
                ptr::null_mut()
            }
        }
    })
}

struct ToWriter<'a>(&'a mut crate::capi::imp::AnyWriter);

impl EventSink for ToWriter<'_> {
    fn event(&mut self, ev: &Event<'_>) -> Result<()> {
        self.0.event(ev)
    }
}

/// Writes the whole document to a layer 1 writer (EXI, or XML text with
/// `EXI_FORMAT_XML`), ending it. Flush the writer after.
///
/// # Safety
///
/// `d` and `w` are live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     use exi::capi::*;
///     let mut o = core::mem::zeroed::<exi_options>();
///     exi_options_init(&mut o);
///     o.coding = EXI_CODING_BYTE_ALIGNED;
///     let mut cfg = core::mem::zeroed::<exi_writer_config>();
///     cfg.size = core::mem::size_of::<exi_writer_config>() as u32;
///     cfg.options = &o;
///     cfg.header = EXI_HDR_NO_OPTIONS;
///     let w = exi_writer_new(&cfg);
///     let (mut p, mut n) = (null(), 0);
///     let d = exiParseDoc(s!("<a/>"));
///     assert_eq!(exiDocWriteTo(d, w), EXI_OK);                     // ends the document
///     assert_eq!(exi_writer_take(w, &mut p, &mut n), EXI_OK);
///     assert_eq!(core::slice::from_raw_parts(p, n), [0x80, 0x01, 0x02, b'a', 0x00]);
///     assert_eq!(exiDocWriteTo(d, null_mut()), EXI_E_ARG);
///     exiFreeDoc(d);
///     exi_writer_free(w);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiDocWriteTo(
    d: *const RawDoc,
    w: *mut exi_writer,
) -> exi_status {
    guard(EXI_E_INTERNAL, || {
        // SAFETY: the caller's contract.
        let Some(d) = (unsafe { doc(d) }) else { return EXI_E_ARG };
        write_with(w, |s| d.write(s))
    })
}

/// Writes one element and everything in it, with the declarations it
/// needs: a stanza for an open stream.
///
/// # Safety
///
/// `n` and `w` are live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     use exi::capi::*;
///     let mut o = core::mem::zeroed::<exi_options>();
///     exi_options_init(&mut o);
///     o.coding = EXI_CODING_BYTE_ALIGNED;
///     let mut cfg = core::mem::zeroed::<exi_writer_config>();
///     cfg.size = core::mem::size_of::<exi_writer_config>() as u32;
///     cfg.options = &o;
///     cfg.header = EXI_HDR_NO_OPTIONS;
///     let w = exi_writer_new(&cfg);
///     let (mut p, mut n) = (null(), 0);
///     let d = exiParseDoc(s!("<stream><m/></stream>"));
///     let m = (*exiDocGetRootElement(d)).children;
///     assert_eq!(exiNodeWriteTo(m, w), EXI_OK);                    // one element, as a document
///     assert_eq!(exi_writer_end_document(w), EXI_OK);
///     assert_eq!(exi_writer_take(w, &mut p, &mut n), EXI_OK);
///     assert_eq!(core::slice::from_raw_parts(p, n), [0x80, 0x01, 0x02, b'm', 0x00]);
///     exiFreeDoc(d);
///     exi_writer_free(w);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNodeWriteTo(
    n: *const RawNode,
    w: *mut exi_writer,
) -> exi_status {
    guard(EXI_E_INTERNAL, || {
        // SAFETY: the caller's contract.
        let Some((d, id)) = (unsafe { node(n as *const RawCommon) }) else {
            return EXI_E_ARG;
        };
        write_with(w, |s| d.write_subtree(id, s))
    })
}

fn write_with(
    w: *mut exi_writer,
    f: impl FnOnce(&mut ToWriter<'_>) -> Result<()>,
) -> exi_status {
    // SAFETY: a live writer from the caller.
    let Some(o) = (unsafe { crate::capi::writer(w) }) else { return EXI_E_ARG };
    if o.poisoned {
        return EXI_E_STATE;
    }
    o.run(|aw| f(&mut ToWriter(aw)))
}

/// The document as libxml2 dumps it: the declaration, then each
/// top-level node on a line of its own.
fn dump(d: &Document<'_>) -> Option<Vec<u8>> {
    use crate::xml::{PrefixPolicy, XmlWriter, XmlWriterConfig};
    let mut out = b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n".to_vec();
    for n in d.children(d.document_node()) {
        let mut w = XmlWriter::new(
            Vec::new(),
            XmlWriterConfig::new().prefixes(PrefixPolicy::FromEvents),
        );
        d.write_subtree(n, &mut w).ok()?;
        out.extend_from_slice(&w.into_sink());
        out.push(b'\n');
    }
    Some(out)
}

/// `xmlDocDumpMemory`: XML text with a declaration, malloc'd (free with
/// `exiFree`).
///
/// # Safety
///
/// `d` live; `mem` and `size` point to writable storage.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<!--c--><a k='v'><b/></a>"));
///     let (mut mem, mut size) = (null_mut(), 0);
///     exiDocDumpMemory(d, &mut mem, &mut size);
///     let xml = text(mem);
///     assert_eq!(xml, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!--c-->\n<a k=\"v\"><b/></a>\n");
///     assert_eq!(size as usize, xml.len());
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiDocDumpMemory(
    d: *const RawDoc,
    mem: *mut *mut exiChar,
    size: *mut c_int,
) {
    guard((), || {
        if mem.is_null() {
            return;
        }
        // SAFETY: the caller's contract.
        unsafe {
            *mem = ptr::null_mut();
            if !size.is_null() {
                *size = 0;
            }
            let Some(d) = doc(d) else { return };
            let Some(b) = dump(&d) else { return };
            let Ok(n) = c_int::try_from(b.len()) else { return };
            // The text is UTF-8: the XML writer writes only that.
            *mem = out_str(core::str::from_utf8_unchecked(&b));
            if !size.is_null() && !(*mem).is_null() {
                *size = n;
            }
        }
    })
}

/// `xmlDocDumpFormatMemory`: `format` is ignored.
///
/// # Safety
///
/// As `exiDocDumpMemory`.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a><b/></a>"));
///     let (mut mem, mut size) = (null_mut(), 0);
///     exiDocDumpFormatMemory(d, &mut mem, &mut size, 1);           // no indentation is added
///     assert!(text(mem).ends_with("<a><b/></a>\n"));
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiDocDumpFormatMemory(
    d: *const RawDoc,
    mem: *mut *mut exiChar,
    size: *mut c_int,
    _format: c_int,
) {
    // SAFETY: the caller's contract.
    unsafe { exiDocDumpMemory(d, mem, size) }
}

/// One element as XML text, malloc'd: the subtree with the declarations
/// it needs.
///
/// # Safety
///
/// As `exiDocDumpMemory`, for a node.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<r xmlns:x='urn:x'><x:m>hi</x:m></r>"));
///     let m = (*exiDocGetRootElement(d)).children;
///     let (mut mem, mut size) = (null_mut(), 0);
///     exiNodeDumpMemory(m, &mut mem, &mut size);
///     assert_eq!(text(mem), "<x:m xmlns:x=\"urn:x\">hi</x:m>");      // with what it needs
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiNodeDumpMemory(
    n: *const RawNode,
    mem: *mut *mut exiChar,
    size: *mut c_int,
) {
    guard((), || {
        if mem.is_null() {
            return;
        }
        // SAFETY: the caller's contract.
        unsafe {
            *mem = ptr::null_mut();
            let Some((d, id)) = node(n as *const RawCommon) else { return };
            let mut w = crate::xml::XmlWriter::new(
                Vec::new(),
                crate::xml::XmlWriterConfig::new()
                    .prefixes(crate::xml::PrefixPolicy::FromEvents),
            );
            if d.write_subtree(id, &mut w).is_err() {
                return;
            }
            let b = w.into_sink();
            let Ok(n) = c_int::try_from(b.len()) else { return };
            *mem = out_str(core::str::from_utf8_unchecked(&b));
            if !size.is_null() && !(*mem).is_null() {
                *size = n;
            }
        }
    })
}

/// `xmlSaveFile`: the octets written, or -1.
///
/// # Safety
///
/// `filename` NUL-terminated; `d` live.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let path = std::env::temp_dir().join(format!("exi-save-file-{}.xml", std::process::id()));
///     let p = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
///     let d = exiParseDoc(s!("<a/>"));
///     let n = exiSaveFile(p.as_ptr(), d);
///     let saved = std::fs::read_to_string(&path).unwrap();
///     assert_eq!(n as usize, saved.len());
///     assert!(saved.ends_with("<a/>\n"));
///     std::fs::remove_file(&path).unwrap();
///     assert_eq!(exiSaveFile(p.as_ptr(), null()), -1);
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiSaveFile(
    filename: *const c_char,
    d: *const RawDoc,
) -> c_int {
    guard(-1, || {
        // SAFETY: the caller's contract.
        let (Some(f), Some(d)) =
            (unsafe { cs(filename as *const exiChar) }, unsafe { doc(d) })
        else {
            return -1;
        };
        match dump(&d) {
            Some(b) if std::fs::write(f, &b).is_ok() => {
                c_int::try_from(b.len()).unwrap_or(-1)
            }
            _ => -1,
        }
    })
}

/// `xmlSaveFormatFile`: `format` is ignored.
///
/// # Safety
///
/// As `exiSaveFile`.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let path = std::env::temp_dir().join(format!("exi-save-format-{}.xml", std::process::id()));
///     let p = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
///     let d = exiParseDoc(s!("<a/>"));
///     assert!(exiSaveFormatFile(p.as_ptr(), d, 1) > 0);
///     std::fs::remove_file(&path).unwrap();
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiSaveFormatFile(
    filename: *const c_char,
    d: *const RawDoc,
    _format: c_int,
) -> c_int {
    // SAFETY: the caller's contract.
    unsafe { exiSaveFile(filename, d) }
}

/// `xmlFree`: frees a string or array this API returned.
///
/// # Safety
///
/// `p` is NULL or from this API, freed once.
///
/// ```
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_dom.rs")); } use fixture::*;
/// unsafe {
///     let d = exiParseDoc(s!("<a>t</a>"));
///     let p = exiNodeGetContent(exiDocGetRootElement(d));          // malloc'd
///     exiFree(p.cast());
///     exiFree(null_mut());                                         // no-op
///     exiFreeDoc(d);
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exiFree(p: *mut c_void) {
    // SAFETY: the caller's contract; the memory came from malloc.
    unsafe { free(p) }
}
