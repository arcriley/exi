use core::ffi::CStr;

use crate::python::call::{free, ignore};
use crate::python::ffi::{ExiPyMethodDef, ExiPyTypeDef};
use crate::python::value::ExiPyVal;

static DOC: &CStr = c"DTDHandler()

Handle DTD events (notation and unparsed entity declarations).

>>> import exi.sax
>>> dtd = exi.sax.DTDHandler()
>>> dtd.notationDecl('gif', None, 'image/gif')
";

static NOTATION_DOC: &CStr = c"notationDecl(name, publicId, systemId)

Handle a notation declaration event.

>>> import exi.sax
>>> exi.sax.DTDHandler().notationDecl('gif', None, 'image/gif')
";

static UNPARSED_DOC: &CStr =
    c"unparsedEntityDecl(name, publicId, systemId, ndata)

Handle an unparsed entity declaration event.

>>> import exi.sax
>>> exi.sax.DTDHandler().unparsedEntityDecl('logo', None, 'logo.gif', 'gif')
";

static METHODS: &[ExiPyMethodDef] = methods! {
    "notationDecl"(3) => ignore, NOTATION_DOC;
    "unparsedEntityDecl"(4) => ignore, UNPARSED_DOC;
};

/// Type descriptor for `exi.sax.DTDHandler`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!("DTDHandler"(0) => |_| ExiPyVal::object((), &TYPE_DEF)),
    free_fn: Some(free::<()>),
    methods: METHODS.as_ptr(),
    ..ExiPyTypeDef::new(c"DTDHandler", c"exi.sax.DTDHandler", DOC)
};
