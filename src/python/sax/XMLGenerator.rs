use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::coding::Sink;
use crate::xml::{PrefixPolicy, XmlWriter, XmlWriterConfig};
use crate::{Error, ErrorKind, EventSink};

use crate::python::ffi::{
    ExiPyErr, ExiPyKwName, ExiPyMethodDef, ExiPyPropDef, ExiPyResult,
    ExiPyTypeDef, ExiPyVal, ExiPyValTag,
};

use super::ContentHandler;
use super::host::{
    HostRef, call_method, dict_foreach, discard_result, get_stdout, has_attr,
    str_to_val, tuple2_parts,
};

static DOC: &[u8] = b"\
XMLGenerator(out=None, encoding='iso-8859-1', short_empty_elements=False)\n\
\n\
SAX ContentHandler (and LexicalHandler) that writes XML events to a stream.\n\
\n\
    >>> import io, exi.sax\n\
    >>> buf = io.StringIO()\n\
    >>> g = exi.sax.XMLGenerator(buf, encoding='utf-8', short_empty_elements=True)\n\
    >>> g.startDocument()\n\
    >>> g.startElement('item', exi.sax.AttributesImpl({'id': '1'}))\n\
    >>> g.characters('hello')\n\
    >>> g.endElement('item')\n\
    >>> g.endDocument()\n\
    >>> buf.getvalue()\n\
    '<?xml version=\"1.0\" encoding=\"utf-8\"?>\\n<item id=\"1\">hello</item>'\n\0";

static START_DOC_DOC: &[u8] = b"\
startDocument()\n\n\
Write the XML declaration.\n\
\n\
    >>> import io, exi.sax\n\
    >>> buf = io.StringIO()\n\
    >>> g = exi.sax.XMLGenerator(buf, encoding='utf-8')\n\
    >>> g.startDocument()\n\
    >>> buf.getvalue().startswith('<?xml ')\n\
    True\n\0";

static END_DOC_DOC: &[u8] = b"\
endDocument()\n\n\
Finish writing the XML document and flush output.\n\
\n\
    >>> import io, exi.sax\n\
    >>> buf = io.StringIO()\n\
    >>> g = exi.sax.XMLGenerator(buf)\n\
    >>> g.startElement('a', exi.sax.AttributesImpl({}))\n\
    >>> g.endElement('a')\n\
    >>> g.endDocument()\n\
    >>> buf.getvalue()\n\
    '<a/>'\n\0";

static START_PREFIX_DOC: &[u8] = b"\
startPrefixMapping(prefix, uri)\n\n\
Begin a namespace prefix mapping for the next element.\n\
\n\
    >>> import io, exi.sax\n\
    >>> buf = io.StringIO()\n\
    >>> g = exi.sax.XMLGenerator(buf)\n\
    >>> g.startPrefixMapping('p', 'urn:p')\n\
    >>> g.startElementNS(('urn:p', 'a'), 'p:a', exi.sax.AttributesNSImpl({}, {}))\n\
    >>> g.endElementNS(('urn:p', 'a'), 'p:a')\n\
    >>> g.endPrefixMapping('p')\n\
    >>> g.endDocument()\n\
    >>> buf.getvalue()\n\
    '<p:a xmlns:p=\"urn:p\"/>'\n\0";

static END_PREFIX_DOC: &[u8] = b"\
endPrefixMapping(prefix)\n\n\
End a namespace prefix mapping.\n\
\n\
    >>> import io, exi.sax\n\
    >>> g = exi.sax.XMLGenerator(io.StringIO())\n\
    >>> g.startPrefixMapping('p', 'urn:p')\n\
    >>> g.endPrefixMapping('p')\n\0";

static START_ELEM_DOC: &[u8] = b"\
startElement(name, attrs)\n\n\
Write the start tag of an element.\n\
\n\
    >>> import io, exi.sax\n\
    >>> buf = io.StringIO()\n\
    >>> g = exi.sax.XMLGenerator(buf)\n\
    >>> g.startElement('tag', exi.sax.AttributesImpl({'k': 'v'}))\n\
    >>> g.endElement('tag')\n\
    >>> g.endDocument()\n\
    >>> buf.getvalue()\n\
    '<tag k=\"v\"/>'\n\0";

static END_ELEM_DOC: &[u8] = b"\
endElement(name)\n\n\
Write the end tag of an element.\n\
\n\
    >>> import io, exi.sax\n\
    >>> buf = io.StringIO()\n\
    >>> g = exi.sax.XMLGenerator(buf)\n\
    >>> g.startElement('tag', exi.sax.AttributesImpl({}))\n\
    >>> g.endElement('tag')\n\
    >>> g.endDocument()\n\
    >>> buf.getvalue()\n\
    '<tag/>'\n\0";

static START_ELEM_NS_DOC: &[u8] = b"\
startElementNS(name, qname, attrs)\n\n\
Write the start tag of a namespace-qualified element.\n\
\n\
    >>> import io, exi.sax\n\
    >>> buf = io.StringIO()\n\
    >>> g = exi.sax.XMLGenerator(buf)\n\
    >>> g.startElementNS((None, 'tag'), 'tag', exi.sax.AttributesNSImpl({}, {}))\n\
    >>> g.endElementNS((None, 'tag'), 'tag')\n\
    >>> g.endDocument()\n\
    >>> buf.getvalue()\n\
    '<tag/>'\n\0";

static END_ELEM_NS_DOC: &[u8] = b"\
endElementNS(name, qname)\n\n\
Write the end tag of a namespace-qualified element.\n\
\n\
    >>> import io, exi.sax\n\
    >>> buf = io.StringIO()\n\
    >>> g = exi.sax.XMLGenerator(buf)\n\
    >>> g.startElementNS((None, 'tag'), 'tag', exi.sax.AttributesNSImpl({}, {}))\n\
    >>> g.endElementNS((None, 'tag'), 'tag')\n\
    >>> g.endDocument()\n\
    >>> buf.getvalue()\n\
    '<tag/>'\n\0";

static CHARS_DOC: &[u8] = b"\
characters(content)\n\n\
Write escaped character data.\n\
\n\
    >>> import io, exi.sax\n\
    >>> buf = io.StringIO()\n\
    >>> g = exi.sax.XMLGenerator(buf)\n\
    >>> g.startElement('p', exi.sax.AttributesImpl({}))\n\
    >>> g.characters('a < b & c')\n\
    >>> g.endElement('p')\n\
    >>> g.endDocument()\n\
    >>> buf.getvalue()\n\
    '<p>a &lt; b &amp; c</p>'\n\0";

static IGNORABLE_WS_DOC: &[u8] = b"\
ignorableWhitespace(whitespace)\n\n\
Write ignorable whitespace.\n\
\n\
    >>> import io, exi.sax\n\
    >>> buf = io.StringIO()\n\
    >>> g = exi.sax.XMLGenerator(buf)\n\
    >>> g.startElement('p', exi.sax.AttributesImpl({}))\n\
    >>> g.ignorableWhitespace('  ')\n\
    >>> g.endElement('p')\n\
    >>> g.endDocument()\n\
    >>> buf.getvalue()\n\
    '<p>  </p>'\n\0";

static PI_DOC: &[u8] = b"\
processingInstruction(target, data)\n\n\
Write a processing instruction.\n\
\n\
    >>> import io, exi.sax\n\
    >>> buf = io.StringIO()\n\
    >>> g = exi.sax.XMLGenerator(buf)\n\
    >>> g.processingInstruction('pi', 'val')\n\
    >>> g.startElement('a', exi.sax.AttributesImpl({}))\n\
    >>> g.endElement('a')\n\
    >>> g.endDocument()\n\
    >>> buf.getvalue()\n\
    '<?pi val?><a/>'\n\0";

static COMMENT_DOC: &[u8] = b"\
comment(content)\n\n\
Write an XML comment.\n\
\n\
    >>> import io, exi.sax\n\
    >>> buf = io.StringIO()\n\
    >>> g = exi.sax.XMLGenerator(buf)\n\
    >>> g.comment(' note ')\n\
    >>> g.startElement('a', exi.sax.AttributesImpl({}))\n\
    >>> g.endElement('a')\n\
    >>> g.endDocument()\n\
    >>> buf.getvalue()\n\
    '<!-- note --><a/>'\n\0";

static NEW_KW_NAMES: &[ExiPyKwName] = &[
    ExiPyKwName::from_bytes(b"out\0"),
    ExiPyKwName::from_bytes(b"encoding\0"),
    ExiPyKwName::from_bytes(b"short_empty_elements\0"),
    ExiPyKwName::NULL,
];

struct PyOutSink {
    out: HostRef,
    is_text: bool,
}

impl PyOutSink {
    fn write_raw(&self, octets: &[u8]) -> Result<(), Error> {
        if octets.is_empty() {
            return Ok(());
        }
        let val = if self.is_text {
            let s = core::str::from_utf8(octets)
                .map_err(|_| Error::new(ErrorKind::Io, "non-utf8 output"))?;
            str_to_val(s)
        } else {
            ExiPyVal {
                tag: ExiPyValTag::Bytes,
                int_val: 0,
                ptr: octets.as_ptr() as *mut c_void,
                len: octets.len(),
                cap: 0,
                type_def: ptr::null(),
            }
        };
        let r = call_method(self.out.as_ptr(), b"write\0", &[val]);
        if r.err != ExiPyErr::Ok {
            return Err(Error::new(ErrorKind::Io, "write failed"));
        }
        let _ = discard_result(r);
        Ok(())
    }
}

impl Sink for PyOutSink {
    fn write(&mut self, octets: &[u8]) -> crate::Result<()> {
        self.write_raw(octets)
    }
}

struct XMLGeneratorState {
    writer: XmlWriter<PyOutSink>,
    out: HostRef,
    encoding: String,
    is_text: bool,
    pending_ns: Vec<(String, String)>,
    short_empty: bool,
}

impl XMLGeneratorState {
    fn write_raw_str(&self, s: &str) -> ExiPyResult {
        let sink = PyOutSink { out: self.out.clone(), is_text: self.is_text };
        if sink.write_raw(s.as_bytes()).is_err() {
            return ExiPyResult::err(
                ExiPyErr::RuntimeError,
                b"failed to write to output\0",
            );
        }
        ExiPyResult::ok_none()
    }
}

unsafe extern "C" fn xmlgen_new(
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let args = if argc > 0 && !argv.is_null() {
            core::slice::from_raw_parts(argv, argc)
        } else {
            &[]
        };
        let out = if !args.is_empty()
            && args[0].tag != ExiPyValTag::None
            && args[0].tag != ExiPyValTag::Unset
        {
            let Some(r) = HostRef::from_val(&args[0]) else {
                return ExiPyResult::err(
                    ExiPyErr::TypeError,
                    b"XMLGenerator() expected a writable file-like object\0",
                );
            };
            r
        } else {
            let r = get_stdout();
            if r.err != ExiPyErr::Ok {
                return r;
            }
            let Some(href) = HostRef::from_val(&r.val) else {
                return ExiPyResult::err(
                    ExiPyErr::RuntimeError,
                    b"sys.stdout unavailable\0",
                );
            };
            href
        };

        let encoding = if args.len() >= 2
            && args[1].tag != ExiPyValTag::None
            && args[1].tag != ExiPyValTag::Unset
        {
            match args[1].as_utf8() {
                Some(s) => String::from(s),
                None => {
                    return ExiPyResult::err(
                        ExiPyErr::TypeError,
                        b"encoding must be a string\0",
                    );
                }
            }
        } else {
            String::from("iso-8859-1")
        };

        let short_empty = if args.len() >= 3
            && args[2].tag != ExiPyValTag::Unset
        {
            match args[2].tag {
                ExiPyValTag::Bool | ExiPyValTag::Int => args[2].int_val != 0,
                _ => {
                    return ExiPyResult::err(
                        ExiPyErr::TypeError,
                        b"short_empty_elements must be a bool\0",
                    );
                }
            }
        } else {
            false
        };

        let is_text = has_attr(out.as_ptr(), b"newlines\0");
        let sink = PyOutSink { out: out.clone(), is_text };
        let cfg = XmlWriterConfig::new().prefixes(PrefixPolicy::FromEvents);
        let writer = XmlWriter::new(sink, cfg);
        let ptr = Box::into_raw(Box::new(XMLGeneratorState {
            writer,
            out,
            encoding,
            is_text,
            pending_ns: Vec::new(),
            short_empty,
        }));
        ExiPyResult::ok(ExiPyVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
    })
}

unsafe extern "C" fn xmlgen_free(handle: *mut c_void) {
    crate::python::ffi::guard(|| unsafe {
        if !handle.is_null() {
            drop(Box::from_raw(handle.cast::<XMLGeneratorState>()));
        }
    })
}

unsafe extern "C" fn xmlgen_start_doc(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 0 {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"startDocument() takes 0 arguments\0",
            );
        }
        let st = &mut *handle.cast::<XMLGeneratorState>();
        let decl =
            format!("<?xml version=\"1.0\" encoding=\"{}\"?>\n", st.encoding);
        st.write_raw_str(&decl)
    })
}

unsafe extern "C" fn xmlgen_end_doc(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 0 {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"endDocument() takes 0 arguments\0",
            );
        }
        let st = &mut *handle.cast::<XMLGeneratorState>();
        if st.writer.end_document().is_err() {
            return ExiPyResult::err(
                ExiPyErr::RuntimeError,
                b"endDocument() failed\0",
            );
        }
        ExiPyResult::ok_none()
    })
}

unsafe extern "C" fn xmlgen_start_prefix(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 2 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"startPrefixMapping() takes 2 arguments\0",
            );
        }
        let args = core::slice::from_raw_parts(argv, 2);
        let prefix = match args[0].tag {
            ExiPyValTag::None => "",
            _ => match args[0].as_utf8() {
                Some(s) => s,
                None => {
                    return ExiPyResult::err(
                        ExiPyErr::TypeError,
                        b"expected str prefix\0",
                    );
                }
            },
        };
        let Some(uri) = args[1].as_utf8() else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"expected str uri\0",
            );
        };
        let st = &mut *handle.cast::<XMLGeneratorState>();
        st.pending_ns.push((String::from(prefix), String::from(uri)));
        ExiPyResult::ok_none()
    })
}

unsafe extern "C" fn xmlgen_end_prefix(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    if argc != 1 {
        return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"endPrefixMapping() takes 1 argument\0",
        );
    }
    ExiPyResult::ok_none()
}

fn emit_attrs_from_mapping(
    writer: &mut XmlWriter<PyOutSink>,
    attrs_val: &ExiPyVal,
    is_ns: bool,
) -> ExiPyResult {
    // attrs_val can be a dict or an AttributesImpl/AttributesNSImpl
    // (which has .items())
    let items_res = call_method(attrs_val.len as *mut c_void, b"items\0", &[]);
    let items_obj = if attrs_val.tag == ExiPyValTag::PyObj
        && !attrs_val.ptr.is_null()
    {
        // If it's a Python dict, dict_foreach works directly; otherwise
        // call .items()
        let mut pairs: Vec<(String, String)> = Vec::new();
        struct Ctx<'a> {
            pairs: &'a mut Vec<(String, String)>,
            is_ns: bool,
        }
        unsafe extern "C" fn cb(
            ctx: *mut c_void,
            k: *const ExiPyVal,
            v: *const ExiPyVal,
        ) -> bool {
            crate::python::ffi::guard(|| unsafe {
                let c = &mut *ctx.cast::<Ctx<'_>>();
                let val_s = (*v).as_utf8().unwrap_or("");
                if c.is_ns && (*k).tag == ExiPyValTag::PyObj {
                    if let Some((_u, l)) = tuple2_parts((*k).ptr) {
                        let local = l.as_utf8().unwrap_or("");
                        c.pairs
                            .push((String::from(local), String::from(val_s)));
                        return true;
                    }
                }
                if let Some(ks) = (*k).as_utf8() {
                    c.pairs.push((String::from(ks), String::from(val_s)));
                }
                true
            })
        }
        let mut ctx = Ctx { pairs: &mut pairs, is_ns };
        let dr = dict_foreach(attrs_val.ptr, cb, (&raw mut ctx).cast());
        if dr.err == ExiPyErr::Ok {
            for (k, v) in pairs {
                if writer.attribute(k.as_str(), v.as_str()).is_err() {
                    return ExiPyResult::err(
                        ExiPyErr::RuntimeError,
                        b"failed to write attribute\0",
                    );
                }
            }
            return ExiPyResult::ok_none();
        }
        // Not a dict; try .items()
        call_method(attrs_val.ptr, b"items\0", &[])
    } else {
        items_res
    };

    if items_obj.err != ExiPyErr::Ok {
        return ExiPyResult::ok_none();
    }
    let Some(items_ref) = HostRef::from_val(&items_obj.val) else {
        return ExiPyResult::ok_none();
    };
    // Iterate items_ref? If it's AttributesImpl/AttributesNSImpl, we
    // can call `keys()` or `__getitem__`? Actually, AttributesImpl
    // stores a `dict` inside `AttributesState`!
    if attrs_val.tag == ExiPyValTag::Obj && !attrs_val.ptr.is_null() {
        let a_st = unsafe {
            &*attrs_val.ptr.cast::<super::AttributesImpl::AttributesState>()
        };
        let mut entries: Vec<(Option<String>, String, String)> = Vec::new();
        struct Ctx<'a> {
            entries: &'a mut Vec<(Option<String>, String, String)>,
            is_ns: bool,
        }
        unsafe extern "C" fn cb(
            ctx: *mut c_void,
            k: *const ExiPyVal,
            v: *const ExiPyVal,
        ) -> bool {
            crate::python::ffi::guard(|| unsafe {
                let c = &mut *ctx.cast::<Ctx<'_>>();
                let val_s = (*v).as_utf8().unwrap_or("");
                if c.is_ns && (*k).tag == ExiPyValTag::PyObj {
                    if let Some((u, l)) = tuple2_parts((*k).ptr) {
                        let uri = u
                            .as_utf8()
                            .filter(|s| !s.is_empty())
                            .map(String::from);
                        let local = l.as_utf8().unwrap_or("");
                        c.entries.push((
                            uri,
                            String::from(local),
                            String::from(val_s),
                        ));
                        return true;
                    }
                }
                if let Some(ks) = (*k).as_utf8() {
                    c.entries.push((
                        None,
                        String::from(ks),
                        String::from(val_s),
                    ));
                }
                true
            })
        }
        let mut ctx = Ctx { entries: &mut entries, is_ns };
        let _ = dict_foreach(a_st.attrs.as_ptr(), cb, (&raw mut ctx).cast());
        for (uri, local, val) in entries {
            let res = match uri {
                Some(ref u) => writer
                    .attribute((u.as_str(), local.as_str()), val.as_str()),
                None => writer.attribute(local.as_str(), val.as_str()),
            };
            if res.is_err() {
                return ExiPyResult::err(
                    ExiPyErr::RuntimeError,
                    b"failed to write attribute\0",
                );
            }
        }
    }
    drop(items_ref);
    ExiPyResult::ok_none()
}

unsafe extern "C" fn xmlgen_start_elem(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 2 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"startElement() takes 2 arguments\0",
            );
        }
        let args = core::slice::from_raw_parts(argv, 2);
        let Some(name) = args[0].as_utf8() else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"expected str element name\0",
            );
        };
        let st = &mut *handle.cast::<XMLGeneratorState>();
        if st.writer.start_element(name).is_err() {
            return ExiPyResult::err(
                ExiPyErr::RuntimeError,
                b"startElement() failed\0",
            );
        }
        for (p, u) in st.pending_ns.drain(..) {
            if st.writer.namespace(&p, &u).is_err() {
                return ExiPyResult::err(
                    ExiPyErr::RuntimeError,
                    b"namespace() failed\0",
                );
            }
        }
        emit_attrs_from_mapping(&mut st.writer, &args[1], false)
    })
}

unsafe extern "C" fn xmlgen_end_elem(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 1 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"endElement() takes 1 argument\0",
            );
        }
        let st = &mut *handle.cast::<XMLGeneratorState>();
        let _ = st.short_empty;
        if st.writer.end_element().is_err() {
            return ExiPyResult::err(
                ExiPyErr::RuntimeError,
                b"endElement() failed\0",
            );
        }
        ExiPyResult::ok_none()
    })
}

unsafe extern "C" fn xmlgen_start_elem_ns(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 3 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"startElementNS() takes 3 arguments\0",
            );
        }
        let args = core::slice::from_raw_parts(argv, 3);
        let (uri, local) =
            if args[0].tag == ExiPyValTag::PyObj && !args[0].ptr.is_null() {
                if let Some((u, l)) = tuple2_parts(args[0].ptr) {
                    (
                        u.as_utf8().unwrap_or("").into(),
                        l.as_utf8().unwrap_or("").into(),
                    )
                } else {
                    return ExiPyResult::err(
                        ExiPyErr::TypeError,
                        b"expected (uri, localname) tuple\0",
                    );
                }
            } else {
                return ExiPyResult::err(
                    ExiPyErr::TypeError,
                    b"expected (uri, localname) tuple\0",
                );
            };
        let uri_s: String = uri;
        let local_s: String = local;
        let qname_opt = args[1].as_utf8();
        let st = &mut *handle.cast::<XMLGeneratorState>();

        let mut elem_name = crate::Name::new(uri_s.as_str(), local_s.as_str());
        if let Some(qn) = qname_opt {
            if let Some((prefix, _)) = qn.split_once(':') {
                elem_name = elem_name.with_prefix(prefix);
            }
        }
        if st.writer.start_element(elem_name).is_err() {
            return ExiPyResult::err(
                ExiPyErr::RuntimeError,
                b"startElementNS() failed\0",
            );
        }
        for (p, u) in st.pending_ns.drain(..) {
            if st.writer.namespace(&p, &u).is_err() {
                return ExiPyResult::err(
                    ExiPyErr::RuntimeError,
                    b"namespace() failed\0",
                );
            }
        }
        emit_attrs_from_mapping(&mut st.writer, &args[2], true)
    })
}

unsafe extern "C" fn xmlgen_end_elem_ns(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 2 {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"endElementNS() takes 2 arguments\0",
            );
        }
        let st = &mut *handle.cast::<XMLGeneratorState>();
        if st.writer.end_element().is_err() {
            return ExiPyResult::err(
                ExiPyErr::RuntimeError,
                b"endElementNS() failed\0",
            );
        }
        ExiPyResult::ok_none()
    })
}

unsafe extern "C" fn xmlgen_chars(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 1 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"characters() takes 1 argument\0",
            );
        }
        let Some(text) = (&*argv).as_utf8() else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"expected str content\0",
            );
        };
        let st = &mut *handle.cast::<XMLGeneratorState>();
        if st.writer.text(text).is_err() {
            return ExiPyResult::err(
                ExiPyErr::RuntimeError,
                b"characters() failed\0",
            );
        }
        ExiPyResult::ok_none()
    })
}

unsafe extern "C" fn xmlgen_pi(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 2 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"processingInstruction() takes 2 arguments\0",
            );
        }
        let args = core::slice::from_raw_parts(argv, 2);
        let Some(target) = args[0].as_utf8() else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"expected str target\0",
            );
        };
        let Some(data) = args[1].as_utf8() else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"expected str data\0",
            );
        };
        let st = &mut *handle.cast::<XMLGeneratorState>();
        if st.writer.processing_instruction(target, data).is_err() {
            return ExiPyResult::err(
                ExiPyErr::RuntimeError,
                b"processingInstruction() failed\0",
            );
        }
        ExiPyResult::ok_none()
    })
}

unsafe extern "C" fn xmlgen_comment(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 1 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"comment() takes 1 argument\0",
            );
        }
        let Some(text) = (&*argv).as_utf8() else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"expected str comment\0",
            );
        };
        let st = &mut *handle.cast::<XMLGeneratorState>();
        if st.writer.comment(text).is_err() {
            return ExiPyResult::err(
                ExiPyErr::RuntimeError,
                b"comment() failed\0",
            );
        }
        ExiPyResult::ok_none()
    })
}

static METHODS: &[ExiPyMethodDef] = &[
    ExiPyMethodDef::new(b"startDocument\0", START_DOC_DOC, xmlgen_start_doc),
    ExiPyMethodDef::new(b"endDocument\0", END_DOC_DOC, xmlgen_end_doc),
    ExiPyMethodDef::new(
        b"startPrefixMapping\0",
        START_PREFIX_DOC,
        xmlgen_start_prefix,
    ),
    ExiPyMethodDef::new(
        b"endPrefixMapping\0",
        END_PREFIX_DOC,
        xmlgen_end_prefix,
    ),
    ExiPyMethodDef::new(b"startElement\0", START_ELEM_DOC, xmlgen_start_elem),
    ExiPyMethodDef::new(b"endElement\0", END_ELEM_DOC, xmlgen_end_elem),
    ExiPyMethodDef::new(
        b"startElementNS\0",
        START_ELEM_NS_DOC,
        xmlgen_start_elem_ns,
    ),
    ExiPyMethodDef::new(
        b"endElementNS\0",
        END_ELEM_NS_DOC,
        xmlgen_end_elem_ns,
    ),
    ExiPyMethodDef::new(b"characters\0", CHARS_DOC, xmlgen_chars),
    ExiPyMethodDef::new(
        b"ignorableWhitespace\0",
        IGNORABLE_WS_DOC,
        xmlgen_chars,
    ),
    ExiPyMethodDef::new(b"processingInstruction\0", PI_DOC, xmlgen_pi),
    ExiPyMethodDef::new(b"comment\0", COMMENT_DOC, xmlgen_comment),
    ExiPyMethodDef::SENTINEL,
];

static PROPS: &[ExiPyPropDef] = &[ExiPyPropDef::SENTINEL];

/// Type descriptor for `exi.sax.XMLGenerator`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    name: c"XMLGenerator".as_ptr(),
    full_name: c"exi.sax.XMLGenerator".as_ptr(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(xmlgen_new),
    free_fn: Some(xmlgen_free),
    str_fn: None,
    len_fn: None,
    contains_fn: None,
    getitem_fn: None,
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: &ContentHandler::TYPE_DEF,
    is_exception: false,
    basetype: true,
    init_fn: None,
    new_kw_names: NEW_KW_NAMES.as_ptr(),
};
