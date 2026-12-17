use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::{c_char, c_void};

use crate::python::ffi::{
    ExiPyConstDef, ExiPyErr, ExiPyKwName, ExiPyMethodDef, ExiPyModuleDef,
    ExiPyModulePtr, ExiPyResult, ExiPyTypePtr, ExiPyVal, ExiPyValTag,
};

#[allow(non_snake_case)]
pub mod AttributesImpl;
#[allow(non_snake_case)]
pub mod AttributesNSImpl;
#[allow(non_snake_case)]
pub mod ContentHandler;
#[allow(non_snake_case)]
pub mod DTDHandler;
#[allow(non_snake_case)]
pub mod EntityResolver;
#[allow(non_snake_case)]
pub mod ErrorHandler;
#[allow(non_snake_case)]
pub mod IncrementalParser;
#[allow(non_snake_case)]
pub mod InputSource;
#[allow(non_snake_case)]
pub mod LexicalHandler;
#[allow(non_snake_case)]
pub mod Locator;
#[allow(non_snake_case)]
pub mod SAXException;
#[allow(non_snake_case)]
pub mod SAXNotRecognizedException;
#[allow(non_snake_case)]
pub mod SAXNotSupportedException;
#[allow(non_snake_case)]
pub mod SAXParseException;
#[allow(non_snake_case)]
pub mod SAXReaderNotAvailable;
#[allow(non_snake_case)]
pub mod XMLFilterBase;
#[allow(non_snake_case)]
pub mod XMLGenerator;
#[allow(non_snake_case)]
pub mod XMLReader;
pub mod host;

use InputSource::InputSourceState;
use XMLReader::{
    FEATURE_EXTERNAL_GES, FEATURE_EXTERNAL_PES, FEATURE_NAMESPACE_PREFIXES,
    FEATURE_NAMESPACES, FEATURE_STRING_INTERNING, FEATURE_VALIDATION,
    PROPERTY_ENCODING, PROPERTY_LEXICAL_HANDLER, XMLReaderState,
};
use host::{HostRef, dict_foreach, str_to_val};

static SAX_DOC: &[u8] = b"\
Layer 1 streaming event interface (SAX) for XML input.\n\
\n\
Mirrors Python's standard library ``xml.sax`` API on top of libexi.\n\
\n\
    >>> import io, exi.sax\n\
    >>> buf = io.StringIO()\n\
    >>> gen = exi.sax.XMLGenerator(buf)\n\
    >>> exi.sax.parseString('<a x=\"1\">hi</a>', gen)\n\
    >>> buf.getvalue()\n\
    '<?xml version=\"1.0\" encoding=\"iso-8859-1\"?>\\n<a x=\"1\">hi</a>'\n\0";

static MAKE_PARSER_DOC: &[u8] = b"\
make_parser(parser_list=())\n\n\
Create and return a new SAX XMLReader parser.\n\
\n\
    >>> import exi.sax\n\
    >>> p = exi.sax.make_parser()\n\
    >>> isinstance(p, exi.sax.XMLReader)\n\
    True\n\0";

static PARSE_DOC: &[u8] = b"\
parse(source, handler, errorHandler=None)\n\n\
Parse an XML document from a filename, InputSource, or file-like object.\n\
\n\
    >>> import io, exi.sax\n\
    >>> buf = io.StringIO()\n\
    >>> exi.sax.parse(io.BytesIO(b'<root><child/></root>'), exi.sax.XMLGenerator(buf))\n\
    >>> buf.getvalue()\n\
    '<?xml version=\"1.0\" encoding=\"iso-8859-1\"?>\\n<root><child/></root>'\n\0";

static PARSE_STRING_DOC: &[u8] = b"\
parseString(string, handler, errorHandler=None)\n\n\
Parse an XML document from a string or bytes object.\n\
\n\
    >>> import io, exi.sax\n\
    >>> buf = io.StringIO()\n\
    >>> exi.sax.parseString('<msg>ok</msg>', exi.sax.XMLGenerator(buf))\n\
    >>> buf.getvalue()\n\
    '<?xml version=\"1.0\" encoding=\"iso-8859-1\"?>\\n<msg>ok</msg>'\n\0";

static ESCAPE_DOC: &[u8] = b"\
escape(data, entities={})\n\n\
Escape '&', '<', and '>' in a string of data.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.escape('a < b & c > d')\n\
    'a &lt; b &amp; c &gt; d'\n\0";

static UNESCAPE_DOC: &[u8] = b"\
unescape(data, entities={})\n\n\
Unescape '&amp;', '&lt;', and '&gt;' in a string of data.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.unescape('a &lt; b &amp; c &gt; d')\n\
    'a < b & c > d'\n\0";

static QUOTEATTR_DOC: &[u8] = b"\
quoteattr(data, entities={})\n\n\
Escape and quote an attribute value.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.quoteattr('say \"hi\"')\n\
    '\\'say \"hi\"\\''\n\0";

static PREPARE_IS_DOC: &[u8] = b"\
prepare_input_source(source, base='')\n\n\
Turn a filename, file-like object, or InputSource into an InputSource.\n\
\n\
    >>> import exi.sax\n\
    >>> src = exi.sax.prepare_input_source('doc.xml')\n\
    >>> src.getSystemId()\n\
    'doc.xml'\n\0";

static KW_MAKE_PARSER: &[ExiPyKwName] =
    &[ExiPyKwName::from_bytes(b"parser_list\0"), ExiPyKwName::NULL];
static KW_PARSE: &[ExiPyKwName] = &[
    ExiPyKwName::from_bytes(b"source\0"),
    ExiPyKwName::from_bytes(b"handler\0"),
    ExiPyKwName::from_bytes(b"errorHandler\0"),
    ExiPyKwName::NULL,
];
static KW_PARSE_STRING: &[ExiPyKwName] = &[
    ExiPyKwName::from_bytes(b"string\0"),
    ExiPyKwName::from_bytes(b"handler\0"),
    ExiPyKwName::from_bytes(b"errorHandler\0"),
    ExiPyKwName::NULL,
];
static KW_ENTITIES: &[ExiPyKwName] = &[
    ExiPyKwName::from_bytes(b"data\0"),
    ExiPyKwName::from_bytes(b"entities\0"),
    ExiPyKwName::NULL,
];
static KW_PREPARE: &[ExiPyKwName] = &[
    ExiPyKwName::from_bytes(b"source\0"),
    ExiPyKwName::from_bytes(b"base\0"),
    ExiPyKwName::NULL,
];

unsafe extern "C" fn fn_make_parser(
    _handle: *mut c_void,
    _argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    let ptr = Box::into_raw(Box::new(XMLReaderState::new()));
    ExiPyResult::ok(ExiPyVal::obj(ptr.cast::<c_void>(), &XMLReader::TYPE_DEF))
}

unsafe extern "C" fn fn_parse(
    _handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc < 2 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"parse(source, handler) requires at least 2 arguments\0",
            );
        }
        let args = core::slice::from_raw_parts(argv, argc);
        if args[0].tag == ExiPyValTag::Unset
            || args[1].tag == ExiPyValTag::Unset
        {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"parse(source, handler) missing required arguments\0",
            );
        }
        let mut reader = XMLReaderState::new();
        reader.content_handler = HostRef::from_val(&args[1]);
        if args.len() >= 3
            && args[2].tag != ExiPyValTag::None
            && args[2].tag != ExiPyValTag::Unset
        {
            reader.error_handler = HostRef::from_val(&args[2]);
        }
        reader.parse_source(&args[0])
    })
}

unsafe extern "C" fn fn_parse_string(
    _handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc < 2 || argv.is_null() {
            return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"parseString(string, handler) requires at least 2 arguments\0",
        );
        }
        let args = core::slice::from_raw_parts(argv, argc);
        if args[0].tag == ExiPyValTag::Unset
            || args[1].tag == ExiPyValTag::Unset
        {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"parseString(string, handler) missing required arguments\0",
            );
        }
        let Some(bytes) = args[0].as_bytes() else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"parseString() expected str or bytes\0",
            );
        };
        let mut reader = XMLReaderState::new();
        reader.content_handler = HostRef::from_val(&args[1]);
        if args.len() >= 3
            && args[2].tag != ExiPyValTag::None
            && args[2].tag != ExiPyValTag::Unset
        {
            reader.error_handler = HostRef::from_val(&args[2]);
        }
        reader.feed_bytes(bytes, true)
    })
}

fn collect_entities(val: &ExiPyVal) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if val.tag != ExiPyValTag::PyObj || val.ptr.is_null() {
        return out;
    }
    unsafe extern "C" fn cb(
        ctx: *mut c_void,
        k: *const ExiPyVal,
        v: *const ExiPyVal,
    ) -> bool {
        crate::python::ffi::guard(|| unsafe {
            let out = &mut *ctx.cast::<Vec<(String, String)>>();
            if let (Some(ks), Some(vs)) = ((*k).as_utf8(), (*v).as_utf8()) {
                out.push((String::from(ks), String::from(vs)));
            }
            true
        })
    }
    let _ = dict_foreach(val.ptr, cb, (&raw mut out).cast());
    out
}

fn escape_str(data: &str, entities: &[(String, String)]) -> String {
    let mut out = String::with_capacity(data.len());
    for ch in data.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    for (k, v) in entities {
        if !k.is_empty() {
            out = out.replace(k.as_str(), v.as_str());
        }
    }
    out
}

unsafe extern "C" fn fn_escape(
    _handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc < 1 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"escape() takes 1 or 2 arguments\0",
            );
        }
        let args = core::slice::from_raw_parts(argv, argc);
        let Some(data) = args[0].as_utf8() else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"escape() expected str\0",
            );
        };
        let entities = if args.len() >= 2 && args[1].tag != ExiPyValTag::Unset
        {
            collect_entities(&args[1])
        } else {
            Vec::new()
        };
        ExiPyResult::ok(str_to_val(&escape_str(data, &entities)))
    })
}

unsafe extern "C" fn fn_unescape(
    _handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc < 1 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"unescape() takes 1 or 2 arguments\0",
            );
        }
        let args = core::slice::from_raw_parts(argv, argc);
        let Some(data) = args[0].as_utf8() else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"unescape() expected str\0",
            );
        };
        let entities = if args.len() >= 2 && args[1].tag != ExiPyValTag::Unset
        {
            collect_entities(&args[1])
        } else {
            Vec::new()
        };
        let mut out = String::from(data);
        for (k, v) in &entities {
            if !k.is_empty() {
                out = out.replace(k.as_str(), v.as_str());
            }
        }
        out = out
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&");
        ExiPyResult::ok(str_to_val(&out))
    })
}

unsafe extern "C" fn fn_quoteattr(
    _handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc < 1 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"quoteattr() takes 1 or 2 arguments\0",
            );
        }
        let args = core::slice::from_raw_parts(argv, argc);
        let Some(data) = args[0].as_utf8() else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"quoteattr() expected str\0",
            );
        };
        let mut entities =
            if args.len() >= 2 && args[1].tag != ExiPyValTag::Unset {
                collect_entities(&args[1])
            } else {
                Vec::new()
            };
        entities.push((String::from("\n"), String::from("&#10;")));
        entities.push((String::from("\r"), String::from("&#13;")));
        entities.push((String::from("\t"), String::from("&#9;")));
        let escaped = escape_str(data, &entities);
        let quoted = if escaped.contains('"') {
            if escaped.contains('\'') {
                alloc::format!("\"{}\"", escaped.replace('"', "&quot;"))
            } else {
                alloc::format!("'{}'", escaped)
            }
        } else {
            alloc::format!("\"{}\"", escaped)
        };
        ExiPyResult::ok(str_to_val(&quoted))
    })
}

unsafe extern "C" fn fn_prepare_input_source(
    _handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc < 1 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"prepare_input_source() takes 1 or 2 arguments\0",
            );
        }
        let args = core::slice::from_raw_parts(argv, argc);
        if args[0].tag == ExiPyValTag::Obj
            && args[0].type_def == &InputSource::TYPE_DEF
        {
            if let Some(r) = HostRef::from_val(&args[0]) {
                return ExiPyResult::ok(r.to_owned_val());
            }
        }
        let mut st = InputSourceState {
            public_id: None,
            system_id: None,
            encoding: None,
            byte_stream: None,
            char_stream: None,
        };
        if let Some(s) = args[0].as_utf8() {
            st.system_id = Some(String::from(s));
        } else if let Some(href) = HostRef::from_val(&args[0]) {
            st.byte_stream = Some(href);
        } else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"expected InputSource, str, or file-like object\0",
            );
        }
        let ptr = Box::into_raw(Box::new(st));
        ExiPyResult::ok(ExiPyVal::obj(
            ptr.cast::<c_void>(),
            &InputSource::TYPE_DEF,
        ))
    })
}

static METHODS: &[ExiPyMethodDef] = &[
    ExiPyMethodDef::with_kwargs(
        b"make_parser\0",
        MAKE_PARSER_DOC,
        fn_make_parser,
        KW_MAKE_PARSER,
    ),
    ExiPyMethodDef::with_kwargs(b"parse\0", PARSE_DOC, fn_parse, KW_PARSE),
    ExiPyMethodDef::with_kwargs(
        b"parseString\0",
        PARSE_STRING_DOC,
        fn_parse_string,
        KW_PARSE_STRING,
    ),
    ExiPyMethodDef::with_kwargs(
        b"escape\0",
        ESCAPE_DOC,
        fn_escape,
        KW_ENTITIES,
    ),
    ExiPyMethodDef::with_kwargs(
        b"unescape\0",
        UNESCAPE_DOC,
        fn_unescape,
        KW_ENTITIES,
    ),
    ExiPyMethodDef::with_kwargs(
        b"quoteattr\0",
        QUOTEATTR_DOC,
        fn_quoteattr,
        KW_ENTITIES,
    ),
    ExiPyMethodDef::with_kwargs(
        b"prepare_input_source\0",
        PREPARE_IS_DOC,
        fn_prepare_input_source,
        KW_PREPARE,
    ),
    ExiPyMethodDef::SENTINEL,
];

static TYPES: &[ExiPyTypePtr] = &[
    ExiPyTypePtr(&SAXException::TYPE_DEF),
    ExiPyTypePtr(&SAXParseException::TYPE_DEF),
    ExiPyTypePtr(&SAXNotRecognizedException::TYPE_DEF),
    ExiPyTypePtr(&SAXNotSupportedException::TYPE_DEF),
    ExiPyTypePtr(&SAXReaderNotAvailable::TYPE_DEF),
    ExiPyTypePtr(&ContentHandler::TYPE_DEF),
    ExiPyTypePtr(&ErrorHandler::TYPE_DEF),
    ExiPyTypePtr(&DTDHandler::TYPE_DEF),
    ExiPyTypePtr(&EntityResolver::TYPE_DEF),
    ExiPyTypePtr(&LexicalHandler::TYPE_DEF),
    ExiPyTypePtr(&Locator::TYPE_DEF),
    ExiPyTypePtr(&InputSource::TYPE_DEF),
    ExiPyTypePtr(&AttributesImpl::TYPE_DEF),
    ExiPyTypePtr(&AttributesNSImpl::TYPE_DEF),
    ExiPyTypePtr(&XMLReader::TYPE_DEF),
    ExiPyTypePtr(&IncrementalParser::TYPE_DEF),
    ExiPyTypePtr(&XMLFilterBase::TYPE_DEF),
    ExiPyTypePtr(&XMLGenerator::TYPE_DEF),
    ExiPyTypePtr::NULL,
];

static SUBMODULES: &[ExiPyModulePtr] = &[ExiPyModulePtr::NULL];

static CONSTANTS: &[ExiPyConstDef] = &[
    ExiPyConstDef {
        name: c"feature_namespaces".as_ptr(),
        val: ExiPyVal::static_str(FEATURE_NAMESPACES),
    },
    ExiPyConstDef {
        name: c"feature_namespace_prefixes".as_ptr(),
        val: ExiPyVal::static_str(FEATURE_NAMESPACE_PREFIXES),
    },
    ExiPyConstDef {
        name: c"feature_string_interning".as_ptr(),
        val: ExiPyVal::static_str(FEATURE_STRING_INTERNING),
    },
    ExiPyConstDef {
        name: c"feature_validation".as_ptr(),
        val: ExiPyVal::static_str(FEATURE_VALIDATION),
    },
    ExiPyConstDef {
        name: c"feature_external_ges".as_ptr(),
        val: ExiPyVal::static_str(FEATURE_EXTERNAL_GES),
    },
    ExiPyConstDef {
        name: c"feature_external_pes".as_ptr(),
        val: ExiPyVal::static_str(FEATURE_EXTERNAL_PES),
    },
    ExiPyConstDef {
        name: c"property_lexical_handler".as_ptr(),
        val: ExiPyVal::static_str(PROPERTY_LEXICAL_HANDLER),
    },
    ExiPyConstDef {
        name: c"property_encoding".as_ptr(),
        val: ExiPyVal::static_str(PROPERTY_ENCODING),
    },
    ExiPyConstDef::SENTINEL,
];

/// Descriptor for the `exi.sax` submodule.
pub static MODULE: ExiPyModuleDef = ExiPyModuleDef {
    name: c"sax".as_ptr(),
    full_name: c"exi.sax".as_ptr(),
    doc: SAX_DOC.as_ptr().cast::<c_char>(),
    methods: METHODS.as_ptr(),
    types: TYPES.as_ptr(),
    submodules: SUBMODULES.as_ptr(),
    constants: CONSTANTS.as_ptr(),
};

/// Returns a null-terminated pointer to the static exi.sax module
/// docstring.
#[unsafe(no_mangle)]
pub extern "C" fn exi_py_sax_doc() -> *const c_char {
    SAX_DOC.as_ptr().cast::<c_char>()
}
