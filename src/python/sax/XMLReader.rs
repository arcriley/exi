use alloc::string::String;
use core::ffi::CStr;

use crate::python::call::{free, ignore};
use crate::python::ffi::{ExiPyMethodDef, ExiPyTypeDef};
use crate::python::value::{
    ExiPyErr, ExiPyVal, ExiPyValTag, PyError, PyResult,
};

use super::InputSource::{self, InputSourceState};
use super::engine::ParserEngine;
use super::host::{HostRef, as_bytes_val, call_method};

pub const FEATURE_NAMESPACES: &str = "http://xml.org/sax/features/namespaces";
pub const FEATURE_NAMESPACE_PREFIXES: &str =
    "http://xml.org/sax/features/namespace-prefixes";
pub const FEATURE_STRING_INTERNING: &str =
    "http://xml.org/sax/features/string-interning";
pub const FEATURE_VALIDATION: &str = "http://xml.org/sax/features/validation";
pub const FEATURE_EXTERNAL_GES: &str =
    "http://xml.org/sax/features/external-general-entities";
pub const FEATURE_EXTERNAL_PES: &str =
    "http://xml.org/sax/features/external-parameter-entities";

pub const PROPERTY_LEXICAL_HANDLER: &str =
    "http://xml.org/sax/properties/lexical-handler";
pub const PROPERTY_ENCODING: &str =
    "http://www.python.org/sax/properties/encoding";

static DOC: &CStr = c"XMLReader()

Interface for reading an XML document using SAX callbacks.

>>> import io, exi.sax
>>> class Counter(exi.sax.ContentHandler):
...     def __init__(self):
...         self.count = 0
...     def startElement(self, name, attrs):
...         self.count += 1
>>> reader = exi.sax.XMLReader()
>>> h = Counter()
>>> reader.setContentHandler(h)
>>> reader.parse(io.BytesIO(b'<a><b/><c/></a>'))
>>> h.count
3
";

static PARSE_DOC: &CStr = c"parse(source)

Parse an XML document from a filename, InputSource, or file-like object.

>>> import io, exi.sax
>>> r = exi.sax.XMLReader()
>>> r.parse(io.StringIO('<root/>'))
";

static GET_CH_DOC: &CStr = c"getContentHandler()

Return the current ContentHandler.

>>> import exi.sax
>>> r = exi.sax.XMLReader()
>>> r.getContentHandler() is None
True
";

static SET_CH_DOC: &CStr = c"setContentHandler(handler)

Set the current ContentHandler.

>>> import exi.sax
>>> r = exi.sax.XMLReader()
>>> h = exi.sax.ContentHandler()
>>> r.setContentHandler(h)
>>> r.getContentHandler() is h
True
";

static GET_DTD_DOC: &CStr = c"getDTDHandler()

Return the current DTDHandler.

>>> import exi.sax
>>> exi.sax.XMLReader().getDTDHandler() is None
True
";

static SET_DTD_DOC: &CStr = c"setDTDHandler(handler)

Set the current DTDHandler.

>>> import exi.sax
>>> r = exi.sax.XMLReader()
>>> d = exi.sax.DTDHandler()
>>> r.setDTDHandler(d)
>>> r.getDTDHandler() is d
True
";

static GET_ER_DOC: &CStr = c"getEntityResolver()

Return the current EntityResolver.

>>> import exi.sax
>>> exi.sax.XMLReader().getEntityResolver() is None
True
";

static SET_ER_DOC: &CStr = c"setEntityResolver(resolver)

Set the current EntityResolver.

>>> import exi.sax
>>> r = exi.sax.XMLReader()
>>> er = exi.sax.EntityResolver()
>>> r.setEntityResolver(er)
>>> r.getEntityResolver() is er
True
";

static GET_EH_DOC: &CStr = c"getErrorHandler()

Return the current ErrorHandler.

>>> import exi.sax
>>> exi.sax.XMLReader().getErrorHandler() is None
True
";

static SET_EH_DOC: &CStr = c"setErrorHandler(handler)

Set the current ErrorHandler.

>>> import exi.sax
>>> r = exi.sax.XMLReader()
>>> eh = exi.sax.ErrorHandler()
>>> r.setErrorHandler(eh)
>>> r.getErrorHandler() is eh
True
";

static SET_LOCALE_DOC: &CStr = c"setLocale(locale)

Allow an application to set the locale for errors and warnings.

>>> import exi.sax
>>> exi.sax.XMLReader().setLocale('en_US')
";

static GET_FEATURE_DOC: &CStr = c"getFeature(name)

Return the current setting for feature 'name'.

>>> import exi.sax
>>> r = exi.sax.XMLReader()
>>> r.getFeature('http://xml.org/sax/features/namespaces')
False
";

static SET_FEATURE_DOC: &CStr = c"setFeature(name, state)

Set the state of feature 'name'.

>>> import exi.sax
>>> r = exi.sax.XMLReader()
>>> r.setFeature('http://xml.org/sax/features/namespaces', True)
>>> r.getFeature('http://xml.org/sax/features/namespaces')
True
";

static GET_PROPERTY_DOC: &CStr = c"getProperty(name)

Return the current value for property 'name'.

>>> import exi.sax
>>> r = exi.sax.XMLReader()
>>> r.getProperty('http://xml.org/sax/properties/lexical-handler') is None
True
";

static SET_PROPERTY_DOC: &CStr = c"setProperty(name, value)

Set the value of property 'name'.

>>> import exi.sax
>>> r = exi.sax.XMLReader()
>>> lh = exi.sax.LexicalHandler()
>>> r.setProperty('http://xml.org/sax/properties/lexical-handler', lh)
>>> r.getProperty('http://xml.org/sax/properties/lexical-handler') is lh
True
";

#[derive(Default)]
pub struct XMLReaderState {
    pub content_handler: Option<HostRef>,
    pub dtd_handler: Option<HostRef>,
    pub entity_resolver: Option<HostRef>,
    pub error_handler: Option<HostRef>,
    pub lexical_handler: Option<HostRef>,
    pub feature_namespaces: bool,
    pub feature_namespace_prefixes: bool,
    pub encoding: Option<String>,
    pub system_id: Option<String>,
    pub public_id: Option<String>,
    pub(super) engine: Option<ParserEngine>,
}

type State = XMLReaderState;

impl XMLReaderState {
    pub fn into_object(self) -> ExiPyVal {
        ExiPyVal::object(self, &TYPE_DEF)
    }

    pub(super) fn reset_engine(&mut self) {
        self.engine = None;
    }

    /// Parses the last of the input and gets ready for another
    /// document.
    pub(super) fn finish(&mut self, data: &[u8]) -> PyResult<()> {
        let result = self.feed_bytes(data, true);
        self.reset_engine();
        result
    }

    /// Parses an `InputSource`, a filename or an object with `read()`.
    pub fn parse_source(&mut self, source: &ExiPyVal) -> PyResult<()> {
        self.reset_engine();
        if source.has_handle(&InputSource::TYPE_DEF) {
            let source = unsafe { &*source.ptr.cast::<InputSourceState>() };
            self.system_id = source.system_id.clone();
            self.public_id = source.public_id.clone();
            let streams = [&source.byte_stream, &source.char_stream];
            if let Some(stream) = streams.into_iter().flatten().next() {
                return self.parse_stream(stream);
            }
            if let Some(path) = &source.system_id {
                return self.parse_file(path);
            }
            return Err(PyError::new(
                ExiPyErr::ValueError,
                c"InputSource has no stream or systemId",
            ));
        }
        if let Some(path) = source.as_utf8() {
            self.system_id = Some(path.into());
            return self.parse_file(path);
        }
        match source.tag {
            ExiPyValTag::PyObj => HostRef::from_val(source),
            _ => None,
        }
        .ok_or(PyError::type_error(
            c"parse() expected filename, InputSource, or file-like object",
        ))
        .and_then(|stream| self.parse_stream(&stream))
    }

    fn parse_file(&mut self, path: &str) -> PyResult<()> {
        let bytes = std::fs::read(path)
            .map_err(|_| PyError::runtime(c"failed to read file"))?;
        self.finish(&bytes)
    }

    fn parse_stream(&mut self, stream: &HostRef) -> PyResult<()> {
        let result = self.read_all(stream);
        self.reset_engine();
        result
    }

    /// Feeds what `stream.read()` returns until it is empty or `None`.
    fn read_all(&mut self, stream: &HostRef) -> PyResult<()> {
        loop {
            let chunk = call_method(stream, c"read", &[ExiPyVal::int(65536)])?;
            let Some(chunk) = HostRef::from_val(&chunk) else {
                return self.feed_bytes(&[], true);
            };
            let Some(val) = as_bytes_val(&chunk) else {
                let msg = c"stream.read() must return str or bytes";
                return Err(PyError::type_error(msg));
            };
            let bytes = val.as_bytes().unwrap_or(&[]);
            self.feed_bytes(bytes, bytes.is_empty())?;
            if bytes.is_empty() {
                return Ok(());
            }
        }
    }
}

const FEATURE: &CStr = c"feature not recognized";
const PROPERTY: &CStr = c"property not recognized";

fn get_feature(st: &State, [name]: &[ExiPyVal; 1]) -> PyResult<bool> {
    match name.text(c"expected str feature name")? {
        FEATURE_NAMESPACES => Ok(st.feature_namespaces),
        FEATURE_NAMESPACE_PREFIXES => Ok(st.feature_namespace_prefixes),
        FEATURE_STRING_INTERNING => Ok(true),
        FEATURE_VALIDATION | FEATURE_EXTERNAL_GES | FEATURE_EXTERNAL_PES => {
            Ok(false)
        }
        _ => Err(PyError::new(ExiPyErr::SaxNotRecognized, FEATURE)),
    }
}

fn set_feature(st: &mut State, [name, state]: &[ExiPyVal; 2]) -> PyResult<()> {
    let refuse = |msg| Err(PyError::new(ExiPyErr::SaxNotSupported, msg));
    let name = name.text(c"expected str feature name")?;
    let state = state.flag(c"expected bool state")?;
    match name {
        FEATURE_NAMESPACES => st.feature_namespaces = state,
        FEATURE_NAMESPACE_PREFIXES => st.feature_namespace_prefixes = state,
        FEATURE_STRING_INTERNING if !state => {
            return refuse(c"string-interning cannot be disabled");
        }
        FEATURE_VALIDATION | FEATURE_EXTERNAL_GES | FEATURE_EXTERNAL_PES
            if state =>
        {
            return refuse(c"feature is not supported");
        }
        FEATURE_STRING_INTERNING
        | FEATURE_VALIDATION
        | FEATURE_EXTERNAL_GES
        | FEATURE_EXTERNAL_PES => {}
        _ => return Err(PyError::new(ExiPyErr::SaxNotRecognized, FEATURE)),
    }
    Ok(())
}

fn get_property(st: &State, [name]: &[ExiPyVal; 1]) -> PyResult {
    match name.text(c"expected str property name")? {
        PROPERTY_LEXICAL_HANDLER => Ok(st.lexical_handler.clone().into()),
        PROPERTY_ENCODING => Ok(st.encoding.clone().into()),
        _ => Err(PyError::new(ExiPyErr::SaxNotRecognized, PROPERTY)),
    }
}

fn set_property(
    st: &mut State,
    [name, value]: &[ExiPyVal; 2],
) -> PyResult<()> {
    match name.text(c"expected str property name")? {
        PROPERTY_LEXICAL_HANDLER => {
            st.lexical_handler = HostRef::from_val(value);
        }
        PROPERTY_ENCODING => {
            if value.given().is_some_and(|v| v.as_bytes().is_none()) {
                let msg = c"expected str or None for encoding";
                return Err(PyError::type_error(msg));
            }
            st.encoding = value.as_utf8().map(String::from);
        }
        _ => return Err(PyError::new(ExiPyErr::SaxNotRecognized, PROPERTY)),
    }
    Ok(())
}

static METHODS: &[ExiPyMethodDef] = methods! {
    "parse"(1) => |st: &mut State, [source]| st.parse_source(source), PARSE_DOC;
    "getContentHandler"(0) => |st: &State, _| {
        st.content_handler.clone()
    }, GET_CH_DOC;
    "setContentHandler"(1) => |st: &mut State, [handler]| {
        st.content_handler = HostRef::from_val(handler)
    }, SET_CH_DOC;
    "getDTDHandler"(0) => |st: &State, _| st.dtd_handler.clone(), GET_DTD_DOC;
    "setDTDHandler"(1) => |st: &mut State, [handler]| {
        st.dtd_handler = HostRef::from_val(handler)
    }, SET_DTD_DOC;
    "getEntityResolver"(0) => |st: &State, _| {
        st.entity_resolver.clone()
    }, GET_ER_DOC;
    "setEntityResolver"(1) => |st: &mut State, [resolver]| {
        st.entity_resolver = HostRef::from_val(resolver)
    }, SET_ER_DOC;
    "getErrorHandler"(0) => |st: &State, _| {
        st.error_handler.clone()
    }, GET_EH_DOC;
    "setErrorHandler"(1) => |st: &mut State, [handler]| {
        st.error_handler = HostRef::from_val(handler)
    }, SET_EH_DOC;
    "setLocale"(1) => ignore, SET_LOCALE_DOC;
    "getFeature"(1) => get_feature, GET_FEATURE_DOC;
    "setFeature"(2) => set_feature, SET_FEATURE_DOC;
    "getProperty"(1) => get_property, GET_PROPERTY_DOC;
    "setProperty"(2) => set_property, SET_PROPERTY_DOC;
};

/// Type descriptor for `exi.sax.XMLReader`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!("XMLReader"(0) => |_| State::default().into_object()),
    free_fn: Some(free::<XMLReaderState>),
    methods: METHODS.as_ptr(),
    ..ExiPyTypeDef::new(c"XMLReader", c"exi.sax.XMLReader", DOC)
};
