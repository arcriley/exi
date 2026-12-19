use core::ffi::CStr;

use crate::python::ffi::ExiPyTypeDef;

use super::{SAXException, SAXNotSupportedException};

static DOC: &CStr = c"SAXReaderNotAvailable(msg, exception=None)

Exception class for a missing parser driver.

>>> import exi.sax
>>> e = exi.sax.SAXReaderNotAvailable('no parser')
>>> isinstance(e, exi.sax.SAXNotSupportedException)
True
>>> e.getMessage()
'no parser'
";

/// Type descriptor for `exi.sax.SAXReaderNotAvailable`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    base_type: &SAXNotSupportedException::TYPE_DEF,
    ..SAXException::subclass(
        c"SAXReaderNotAvailable",
        c"exi.sax.SAXReaderNotAvailable",
        DOC,
    )
};
