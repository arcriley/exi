use core::ffi::{CStr, c_void};
use core::ptr;

use crate::python::call::free;
use crate::python::ffi::{ExiPyMethodDef, ExiPyTypeDef};
use crate::python::value::{ExiPyVal, PyError, PyResult};

use super::XMLReader::{self, XMLReaderState};
use super::host::{HostRef, notify};

static DOC: &CStr = c"XMLFilterBase(parent=None)

Base class for SAX2 filters that sit between an XMLReader and client handlers.

>>> import io, exi.sax
>>> class UpperFilter(exi.sax.XMLFilterBase):
...     def characters(self, content):
...         super().characters(content.upper())
>>> parent = exi.sax.make_parser()
>>> flt = UpperFilter(parent)
>>> buf = io.StringIO()
>>> flt.setContentHandler(exi.sax.XMLGenerator(buf))
>>> flt.parse(io.StringIO('<a>hello</a>'))
>>> 'HELLO' in buf.getvalue()
True
";

static GET_PARENT_DOC: &CStr = c"getParent()

Return the parent XMLReader, or None if not set.

>>> import exi.sax
>>> exi.sax.XMLFilterBase().getParent() is None
True
";

static SET_PARENT_DOC: &CStr = c"setParent(parent)

Set the parent XMLReader.

>>> import exi.sax
>>> f = exi.sax.XMLFilterBase()
>>> p = exi.sax.make_parser()
>>> f.setParent(p)
>>> f.getParent() is p
True
";

static PARSE_DOC: &CStr = c"parse(source)

Parse a document through the parent XMLReader.

>>> import io, exi.sax
>>> f = exi.sax.XMLFilterBase(exi.sax.make_parser())
>>> f.parse(io.StringIO('<a/>'))
";

/// `reader` is first: the methods of `XMLReader` read this as theirs.
#[repr(C)]
struct FilterRepr {
    reader: XMLReaderState,
    parent: Option<HostRef>,
    /// The Python object, borrowed: it owns this state.
    self_ptr: *mut c_void,
}

fn new([parent]: &[ExiPyVal; 1]) -> ExiPyVal {
    let filter = FilterRepr {
        reader: XMLReaderState::default(),
        parent: HostRef::from_val(parent),
        self_ptr: ptr::null_mut(),
    };
    ExiPyVal::object(filter, &TYPE_DEF)
}

fn parse(filter: &FilterRepr, [source]: &[ExiPyVal; 1]) -> PyResult<()> {
    let Some(parent) = &filter.parent else {
        let msg = c"XMLFilterBase has no parent XMLReader";
        return Err(PyError::runtime(msg));
    };
    if !filter.self_ptr.is_null() {
        let this = ExiPyVal::pyobj(filter.self_ptr, false);
        for method in [
            c"setContentHandler",
            c"setErrorHandler",
            c"setDTDHandler",
            c"setEntityResolver",
        ] {
            notify(parent, method, &[this])?;
        }
    }
    notify(parent, c"parse", &[*source])
}

/// Passes an event on to the content handler.
fn forward<const N: usize>(
    filter: &FilterRepr,
    method: &CStr,
    args: &[ExiPyVal; N],
) -> PyResult<()> {
    match &filter.reader.content_handler {
        Some(handler) => notify(handler, method, args),
        None => Ok(()),
    }
}

const COUNT: &CStr = c"wrong argument count";

static METHODS: &[ExiPyMethodDef] = methods! {
    "getParent"(0) => |f: &FilterRepr, _| f.parent.clone(), GET_PARENT_DOC;
    "setParent"(1) => |f: &mut FilterRepr, [parent]| {
        f.parent = HostRef::from_val(parent)
    }, SET_PARENT_DOC;
    "parse"(1) => parse, PARSE_DOC;
    "setDocumentLocator"(1, COUNT) => |f, args| {
        forward(f, c"setDocumentLocator", args)
    }, c"Forward setDocumentLocator.";
    "startDocument"(0, COUNT) => |f, args| {
        forward(f, c"startDocument", args)
    }, c"Forward startDocument.";
    "endDocument"(0, COUNT) => |f, args| {
        forward(f, c"endDocument", args)
    }, c"Forward endDocument.";
    "startPrefixMapping"(2, COUNT) => |f, args| {
        forward(f, c"startPrefixMapping", args)
    }, c"Forward startPrefixMapping.";
    "endPrefixMapping"(1, COUNT) => |f, args| {
        forward(f, c"endPrefixMapping", args)
    }, c"Forward endPrefixMapping.";
    "startElement"(2, COUNT) => |f, args| {
        forward(f, c"startElement", args)
    }, c"Forward startElement.";
    "endElement"(1, COUNT) => |f, args| {
        forward(f, c"endElement", args)
    }, c"Forward endElement.";
    "startElementNS"(3, COUNT) => |f, args| {
        forward(f, c"startElementNS", args)
    }, c"Forward startElementNS.";
    "endElementNS"(2, COUNT) => |f, args| {
        forward(f, c"endElementNS", args)
    }, c"Forward endElementNS.";
    "characters"(1, COUNT) => |f, args| {
        forward(f, c"characters", args)
    }, c"Forward characters.";
    "ignorableWhitespace"(1, COUNT) => |f, args| {
        forward(f, c"ignorableWhitespace", args)
    }, c"Forward ignorableWhitespace.";
    "processingInstruction"(2, COUNT) => |f, args| {
        forward(f, c"processingInstruction", args)
    }, c"Forward processingInstruction.";
    "skippedEntity"(1, COUNT) => |f, args| {
        forward(f, c"skippedEntity", args)
    }, c"Forward skippedEntity.";
};

/// Type descriptor for `exi.sax.XMLFilterBase`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!("XMLFilterBase"["parent"] => new),
    new_kw_names: keywords!("parent"),
    free_fn: Some(free::<FilterRepr>),
    init_fn: Some(method!("XMLFilterBase"["self"] => |f: &mut FilterRepr,
                                                     [this]| {
        f.self_ptr = this.ptr
    })),
    base_type: &XMLReader::TYPE_DEF,
    methods: METHODS.as_ptr(),
    ..ExiPyTypeDef::new(c"XMLFilterBase", c"exi.sax.XMLFilterBase", DOC)
};
