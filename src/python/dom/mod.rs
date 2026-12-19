use alloc::vec::Vec;
use core::ffi::{CStr, c_char};

use crate::dom::Document as ExiDocument;
use crate::grammar::Grammars;
use crate::strings::GlobalStrings;
use crate::xml::{XmlConfig, XmlReader};
use crate::{
    Coding, Options, Reader, ReaderConfig, Writer, WriterConfig, transcode,
};

use crate::python::ffi::{
    ExiPyConstDef, ExiPyMethodDef, ExiPyModuleDef, ExiPyTypePtr,
};
use crate::python::sax::host::{HostRef, as_bytes_val, call_method};
use crate::python::value::{ExiPyVal, PyError, PyResult};

/// One file per Python class, named as it is.
macro_rules! classes {
    ($($name:ident)+) => {
        $(#[allow(non_snake_case)]
        pub mod $name;)+
    };
}

classes! {
    Attr Comment DOMException DOMImplementation Document DocumentFragment DocumentType Element NamedNodeMap Node NodeList ProcessingInstruction Text
}
mod children;
pub mod inner;
mod serialize;

use Document::load_grammar_set;
use inner::DomDocInner;

static DOM_DOC: &CStr =
    cr#"Layer 2 document tree interface (DOM) for XML and EXI.

Mirrors Python's ``xml.dom`` / ``xml.dom.minidom`` API on top of libexi.

>>> import exi.dom
>>> doc = exi.dom.parseString('<catalog><book id="1">EXI</book></catalog>')
>>> doc.documentElement.tagName
'catalog'
>>> doc.getElementsByTagName('book')[0].getAttribute('id')
'1'
"#;

static PARSE_DOC: &CStr =
    c"parse(file, parser=None, bufsize=None, schema=None, strict=False)

Parse an XML or EXI document from a filename or file-like object.

>>> import io, exi.dom
>>> doc = exi.dom.parse(io.BytesIO(b'<root><a/></root>'))
>>> doc.toxml()
'<root><a/></root>'
";

static PARSE_STRING_DOC: &CStr = c"parseString(string, parser=None, schema=None, strict=False)

Parse an XML or EXI document from a str or bytes, optionally with an XSD/EXIG schema.

>>> import exi.dom
>>> doc = exi.dom.parseString('<msg>hello</msg>')
>>> doc.documentElement.firstChild.data
'hello'
";

static GET_IMPL_DOC: &CStr = c"getDOMImplementation(name=None, features=())

Return a DOMImplementation object.

>>> import exi.dom
>>> impl = exi.dom.getDOMImplementation()
>>> impl.hasFeature('XML', '1.0')
True
";

fn is_exi_bytes(bytes: &[u8]) -> bool {
    if bytes.starts_with(b"$EXI") {
        return true;
    }
    let trimmed = bytes.trim_ascii_start();
    if trimmed.starts_with(b"<") || trimmed.starts_with(b"\xef\xbb\xbf<") {
        return false;
    }
    matches!(bytes.first(), Some(b) if (*b & 0b1100_0000) == 0b1000_0000)
}

fn read_exi(
    strings: &'static GlobalStrings,
    grammars: &Grammars<'_>,
    bytes: &[u8],
) -> crate::Result<ExiDocument<'static>> {
    let mut r: Reader = Reader::new(ReaderConfig::new(grammars))?;
    r.feed(bytes);
    r.end_input();
    ExiDocument::read(strings, &mut r)
}

/// Encodes XML text with a schema, so that its values get their types.
fn encode(
    grammars: &Grammars<'_>,
    xml: &[u8],
    strict: bool,
) -> crate::Result<Vec<u8>> {
    let mut r: XmlReader = XmlReader::new(XmlConfig::new(), grammars);
    r.feed(xml);
    r.end_input();
    let options = Options::builder().coding(Coding::BitPacked).strict(strict);
    let config = WriterConfig::new(options.build()?, grammars);
    let mut w = Writer::new(Vec::new(), config)?;
    transcode(&mut r, &mut w)?;
    Ok(w.into_sink())
}

/// Parses EXI or XML. `schema` and `strict` are arguments.
fn parse_bytes(
    bytes: &[u8],
    schema: &ExiPyVal,
    strict: &ExiPyVal,
) -> PyResult {
    let schema = schema.given().and_then(ExiPyVal::as_bytes);
    let strict = strict.flag(STRICT)?;
    let document = DomDocInner::build(|strings| {
        let is_exi = is_exi_bytes(bytes);
        if !is_exi && schema.is_none() {
            return ExiDocument::parse_xml(strings, bytes);
        }
        let set = load_grammar_set(schema)?;
        let grammars = set.attach(strings)?;
        if is_exi {
            return read_exi(strings, &grammars, bytes);
        }
        let exi = encode(&grammars, bytes, strict)?;
        read_exi(strings, &grammars, &exi)
    })?;
    Ok(document.into_object())
}

const STRICT: &CStr = c"strict must be bool";

fn parse_string(
    (): (),
    [string, _parser, schema, strict]: &[ExiPyVal; 4],
) -> PyResult {
    let Some(string) = string.set() else {
        return Err(PyError::type_error(
            c"parseString() missing required argument: 'string'",
        ));
    };
    let Some(bytes) = string.as_bytes() else {
        let msg = c"parseString() expected str or bytes";
        return Err(PyError::type_error(msg));
    };
    parse_bytes(bytes, schema, strict)
}

fn parse(
    (): (),
    [file, _parser, _bufsize, schema, strict]: &[ExiPyVal; 5],
) -> PyResult {
    let Some(file) = file.set() else {
        return Err(PyError::type_error(
            c"parse() missing required argument: 'file'",
        ));
    };
    // Before the file is read.
    strict.flag(STRICT)?;
    if let Some(path) = file.as_utf8() {
        let bytes = std::fs::read(path)
            .map_err(|_| PyError::runtime(c"failed to read file"))?;
        return parse_bytes(&bytes, schema, strict);
    }
    let Some(stream) = HostRef::from_val(file) else {
        return Err(PyError::type_error(
            c"parse() expected filename or file-like object",
        ));
    };
    let data = HostRef::from_val(&call_method(&stream, c"read", &[])?);
    let Some(val) = data.as_ref().and_then(as_bytes_val) else {
        let msg = c"file.read() must return str or bytes";
        return Err(PyError::type_error(msg));
    };
    parse_bytes(val.as_bytes().unwrap_or(&[]), schema, strict)
}

static METHODS: &[ExiPyMethodDef] = methods! {
    "parse"["file", "parser", "bufsize", "schema", "strict"] => parse, PARSE_DOC;
    "parseString"["string", "parser", "schema", "strict"] => parse_string,
        PARSE_STRING_DOC;
    "getDOMImplementation"["name", "features"] => |(), _| {
        DOMImplementation::implementation()
    }, GET_IMPL_DOC;
};

/// A base class comes before its subclasses.
static TYPES: &[ExiPyTypePtr] = &[
    ExiPyTypePtr(&DOMException::TYPE_DEF),
    ExiPyTypePtr(&DOMException::IndexSizeErr::TYPE_DEF),
    ExiPyTypePtr(&DOMException::HierarchyRequestErr::TYPE_DEF),
    ExiPyTypePtr(&DOMException::WrongDocumentErr::TYPE_DEF),
    ExiPyTypePtr(&DOMException::InvalidCharacterErr::TYPE_DEF),
    ExiPyTypePtr(&DOMException::NotFoundErr::TYPE_DEF),
    ExiPyTypePtr(&DOMException::NotSupportedErr::TYPE_DEF),
    ExiPyTypePtr(&DOMException::InuseAttributeErr::TYPE_DEF),
    ExiPyTypePtr(&DOMException::InvalidStateErr::TYPE_DEF),
    ExiPyTypePtr(&DOMException::SyntaxErr::TYPE_DEF),
    ExiPyTypePtr(&DOMException::NamespaceErr::TYPE_DEF),
    ExiPyTypePtr(&DOMException::ValidationErr::TYPE_DEF),
    ExiPyTypePtr(&DOMImplementation::TYPE_DEF),
    ExiPyTypePtr(&NodeList::TYPE_DEF),
    ExiPyTypePtr(&NamedNodeMap::TYPE_DEF),
    ExiPyTypePtr(&Node::TYPE_DEF),
    ExiPyTypePtr(&Document::TYPE_DEF),
    ExiPyTypePtr(&Element::TYPE_DEF),
    ExiPyTypePtr(&Attr::TYPE_DEF),
    ExiPyTypePtr(&Text::TYPE_DEF),
    ExiPyTypePtr(&Comment::TYPE_DEF),
    ExiPyTypePtr(&ProcessingInstruction::TYPE_DEF),
    ExiPyTypePtr(&DocumentType::TYPE_DEF),
    ExiPyTypePtr(&DocumentFragment::TYPE_DEF),
    ExiPyTypePtr::NULL,
];

/// Integer constants of `$module` under their own names.
macro_rules! constants {
    ($($module:ident: $($name:ident)+;)+) => {
        &[
            $($(ExiPyConstDef::new(
                crate::python::call::cstr(concat!(stringify!($name), "\0")),
                ExiPyVal::int($module::$name),
            ),)+)+
            ExiPyConstDef::SENTINEL,
        ]
    };
}

static CONSTANTS: &[ExiPyConstDef] = constants! {
    Node:
        ELEMENT_NODE ATTRIBUTE_NODE TEXT_NODE CDATA_SECTION_NODE
        ENTITY_REFERENCE_NODE ENTITY_NODE PROCESSING_INSTRUCTION_NODE
        COMMENT_NODE DOCUMENT_NODE DOCUMENT_TYPE_NODE
        DOCUMENT_FRAGMENT_NODE NOTATION_NODE;
    DOMException:
        INDEX_SIZE_ERR HIERARCHY_REQUEST_ERR WRONG_DOCUMENT_ERR
        INVALID_CHARACTER_ERR NOT_FOUND_ERR NOT_SUPPORTED_ERR
        INUSE_ATTRIBUTE_ERR INVALID_STATE_ERR SYNTAX_ERR NAMESPACE_ERR
        VALIDATION_ERR;
};

/// Descriptor for the `exi.dom` submodule.
pub static MODULE: ExiPyModuleDef = ExiPyModuleDef {
    methods: METHODS.as_ptr(),
    types: TYPES.as_ptr(),
    constants: CONSTANTS.as_ptr(),
    ..ExiPyModuleDef::new(c"dom", c"exi.dom", DOM_DOC)
};

/// Returns a null-terminated pointer to the static exi.dom module
/// docstring.
#[unsafe(no_mangle)]
pub extern "C" fn exi_py_dom_doc() -> *const c_char {
    DOM_DOC.as_ptr()
}
