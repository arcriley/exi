use core::ffi::CStr;

use crate::python::call::{free, ignore};
use crate::python::ffi::{ExiPyMethodDef, ExiPyTypeDef};
use crate::python::value::{ExiPyVal, ExiPyValTag, PyError, PyResult};

use super::ContentHandler::ONE;
use super::host::raise_obj;

static DOC: &CStr = c"ErrorHandler()

Basic interface for SAX error handlers.

>>> import exi.sax
>>> eh = exi.sax.ErrorHandler()
>>> eh.warning(exi.sax.SAXException('minor'))
>>> eh.fatalError(exi.sax.SAXException('fatal'))
Traceback (most recent call last):
...
exi.sax.SAXException: fatal
";

static ERROR_DOC: &CStr = c"error(exception)

Handle a recoverable error by raising it.

>>> import exi.sax
>>> exi.sax.ErrorHandler().error(exi.sax.SAXException('recoverable'))
Traceback (most recent call last):
...
exi.sax.SAXException: recoverable
";

static FATAL_DOC: &CStr = c"fatalError(exception)

Handle a non-recoverable error by raising it.

>>> import exi.sax
>>> exi.sax.ErrorHandler().fatalError(exi.sax.SAXException('fatal'))
Traceback (most recent call last):
...
exi.sax.SAXException: fatal
";

static WARNING_DOC: &CStr = c"warning(exception)

Handle a warning (default is a no-op).

>>> import exi.sax
>>> exi.sax.ErrorHandler().warning(exi.sax.SAXException('warn'))
";

fn raise((): (), [exc]: &[ExiPyVal; 1]) -> PyResult<()> {
    if exc.tag != ExiPyValTag::PyObj || exc.ptr.is_null() {
        return Err(PyError::type_error(c"expected an exception instance"));
    }
    Err(raise_obj(exc.ptr))
}

static METHODS: &[ExiPyMethodDef] = methods! {
    "error"(1, ONE) => raise, ERROR_DOC;
    "fatalError"(1, ONE) => raise, FATAL_DOC;
    "warning"(1) => ignore, WARNING_DOC;
};

/// Type descriptor for `exi.sax.ErrorHandler`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!("ErrorHandler"(0) => |_| ExiPyVal::object((), &TYPE_DEF)),
    free_fn: Some(free::<()>),
    methods: METHODS.as_ptr(),
    ..ExiPyTypeDef::new(c"ErrorHandler", c"exi.sax.ErrorHandler", DOC)
};
