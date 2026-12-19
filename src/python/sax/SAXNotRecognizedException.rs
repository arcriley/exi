use core::ffi::CStr;

use crate::python::ffi::ExiPyTypeDef;

use super::SAXException;

static DOC: &CStr = c"SAXNotRecognizedException(msg, exception=None)

Exception class for an unrecognized feature or property identifier.

>>> import exi.sax
>>> e = exi.sax.SAXNotRecognizedException('unknown feature')
>>> isinstance(e, exi.sax.SAXException)
True
>>> e.getMessage()
'unknown feature'
";

/// Type descriptor for `exi.sax.SAXNotRecognizedException`.
pub static TYPE_DEF: ExiPyTypeDef = SAXException::subclass(
    c"SAXNotRecognizedException",
    c"exi.sax.SAXNotRecognizedException",
    DOC,
);
