use core::ffi::CStr;

use crate::python::ffi::ExiPyTypeDef;

use super::SAXException;

static DOC: &CStr = c"SAXNotSupportedException(msg, exception=None)

Exception class for an unsupported operation.

>>> import exi.sax
>>> e = exi.sax.SAXNotSupportedException('not supported')
>>> isinstance(e, exi.sax.SAXException)
True
>>> e.getMessage()
'not supported'
";

/// Type descriptor for `exi.sax.SAXNotSupportedException`.
pub static TYPE_DEF: ExiPyTypeDef = SAXException::subclass(
    c"SAXNotSupportedException",
    c"exi.sax.SAXNotSupportedException",
    DOC,
);
