use core::ffi::CStr;

use crate::python::call::{free, ignore};
use crate::python::ffi::{ExiPyMethodDef, ExiPyTypeDef};
use crate::python::value::ExiPyVal;

static DOC: &CStr = cr#"ContentHandler()

Interface for receiving logical document content events.

>>> import exi.sax
>>> class MyHandler(exi.sax.ContentHandler):
...     def __init__(self):
...         self.events = []
...     def startElement(self, name, attrs):
...         self.events.append(('start', name, dict(attrs.items())))
...     def characters(self, content):
...         self.events.append(('text', content))
...     def endElement(self, name):
...         self.events.append(('end', name))
>>> h = MyHandler()
>>> exi.sax.parseString('<a x="1">hi</a>', h)
>>> h.events
[('start', 'a', {'x': '1'}), ('text', 'hi'), ('end', 'a')]
"#;

static SET_LOCATOR_DOC: &CStr = c"setDocumentLocator(locator)

Receive an object for locating the origin of SAX document events.

>>> import exi.sax
>>> exi.sax.ContentHandler().setDocumentLocator(exi.sax.Locator())
";

static START_DOC_DOC: &CStr = c"startDocument()

Receive notification of the beginning of a document.

>>> import exi.sax
>>> exi.sax.ContentHandler().startDocument()
";

static END_DOC_DOC: &CStr = c"endDocument()

Receive notification of the end of a document.

>>> import exi.sax
>>> exi.sax.ContentHandler().endDocument()
";

static START_PREFIX_DOC: &CStr = c"startPrefixMapping(prefix, uri)

Begin the scope of a prefix-URI Namespace mapping.

>>> import exi.sax
>>> exi.sax.ContentHandler().startPrefixMapping('ns', 'urn:example')
";

static END_PREFIX_DOC: &CStr = c"endPrefixMapping(prefix)

End the scope of a prefix-URI mapping.

>>> import exi.sax
>>> exi.sax.ContentHandler().endPrefixMapping('ns')
";

static START_ELEM_DOC: &CStr = c"startElement(name, attrs)

Receive notification of the beginning of an element.

>>> import exi.sax
>>> exi.sax.ContentHandler().startElement('a', exi.sax.AttributesImpl({}))
";

static END_ELEM_DOC: &CStr = c"endElement(name)

Receive notification of the end of an element.

>>> import exi.sax
>>> exi.sax.ContentHandler().endElement('a')
";

static START_ELEM_NS_DOC: &CStr = c"startElementNS(name, qname, attrs)

Receive notification of the beginning of an element in namespace mode.

>>> import exi.sax
>>> exi.sax.ContentHandler().startElementNS(('urn:x', 'a'), 'x:a', exi.sax.AttributesImpl({}))
";

static END_ELEM_NS_DOC: &CStr = c"endElementNS(name, qname)

Receive notification of the end of an element in namespace mode.

>>> import exi.sax
>>> exi.sax.ContentHandler().endElementNS(('urn:x', 'a'), 'x:a')
";

static CHARS_DOC: &CStr = c"characters(content)

Receive notification of character data.

>>> import exi.sax
>>> exi.sax.ContentHandler().characters('hello')
";

static IGNORABLE_WS_DOC: &CStr = c"ignorableWhitespace(whitespace)

Receive notification of ignorable whitespace in element content.

>>> import exi.sax
>>> exi.sax.ContentHandler().ignorableWhitespace('  ')
";

static PI_DOC: &CStr = c"processingInstruction(target, data)

Receive notification of a processing instruction.

>>> import exi.sax
>>> exi.sax.ContentHandler().processingInstruction('pi', 'data')
";

static SKIPPED_ENTITY_DOC: &CStr = c"skippedEntity(name)

Receive notification of a skipped entity.

>>> import exi.sax
>>> exi.sax.ContentHandler().skippedEntity('nbsp')
";

/// Why a handler method refused its arguments.
pub(super) const NONE: &CStr = c"method takes 0 arguments";
pub(super) const ONE: &CStr = c"method takes 1 argument";
pub(super) const TWO: &CStr = c"method takes 2 arguments";
pub(super) const THREE: &CStr = c"method takes 3 arguments";

static METHODS: &[ExiPyMethodDef] = methods! {
    "setDocumentLocator"(1, ONE) => ignore, SET_LOCATOR_DOC;
    "startDocument"(0, NONE) => ignore, START_DOC_DOC;
    "endDocument"(0, NONE) => ignore, END_DOC_DOC;
    "startPrefixMapping"(2, TWO) => ignore, START_PREFIX_DOC;
    "endPrefixMapping"(1, ONE) => ignore, END_PREFIX_DOC;
    "startElement"(2, TWO) => ignore, START_ELEM_DOC;
    "endElement"(1, ONE) => ignore, END_ELEM_DOC;
    "startElementNS"(3, THREE) => ignore, START_ELEM_NS_DOC;
    "endElementNS"(2, TWO) => ignore, END_ELEM_NS_DOC;
    "characters"(1, ONE) => ignore, CHARS_DOC;
    "ignorableWhitespace"(1, ONE) => ignore, IGNORABLE_WS_DOC;
    "processingInstruction"(2, TWO) => ignore, PI_DOC;
    "skippedEntity"(1, ONE) => ignore, SKIPPED_ENTITY_DOC;
};

/// Type descriptor for `exi.sax.ContentHandler`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!("ContentHandler"(0) => |_| ExiPyVal::object((), &TYPE_DEF)),
    free_fn: Some(free::<()>),
    methods: METHODS.as_ptr(),
    ..ExiPyTypeDef::new(c"ContentHandler", c"exi.sax.ContentHandler", DOC)
};
