use core::ffi::{CStr, c_void};

use crate::python::ffi::{ExiPyMethodDef, ExiPyMethodFn, ExiPyTypeDef};
use crate::python::value::{ExiPyVal, PyError, PyResult};

use super::host::{get_attr, message, set_attr};

static DOC: &CStr = c"SAXException(msg, exception=None)

Encapsulate an XML error or warning.

>>> import exi.sax
>>> e = exi.sax.SAXException('bad input')
>>> e.getMessage()
'bad input'
>>> str(e)
'bad input'
>>> e.getException() is None
True
";

static GET_MESSAGE_DOC: &CStr = c"getMessage()

Return a message for this exception.

>>> import exi.sax
>>> exi.sax.SAXException('oops').getMessage()
'oops'
";

static GET_EXCEPTION_DOC: &CStr = c"getException()

Return the embedded exception, or None if there was none.

>>> import exi.sax
>>> inner = ValueError('bad')
>>> exi.sax.SAXException('wrap', inner).getException() is inner
True
";

/// Stores the message and the exception it came from.
pub(super) fn init(
    exc: *mut c_void,
    [msg, cause]: &[ExiPyVal; 2],
) -> PyResult {
    if msg.set().is_none() {
        return Err(PyError::type_error(
            c"SAXException() missing required argument: 'msg'",
        ));
    }
    set_attr(exc, c"_msg", msg)?;
    set_attr(exc, c"_exception", cause.given().unwrap_or(&ExiPyVal::NONE))
}

const INIT: ExiPyMethodFn =
    method!("SAXException"["msg", "exception"] => init);

/// What the subclasses of `SAXException` share.
pub(super) const fn subclass(
    name: &'static CStr,
    full_name: &'static CStr,
    doc: &'static CStr,
) -> ExiPyTypeDef {
    ExiPyTypeDef {
        is_exception: true,
        init_fn: Some(INIT),
        base_type: &TYPE_DEF,
        ..ExiPyTypeDef::new(name, full_name, doc)
    }
}

static METHODS: &[ExiPyMethodDef] = methods! {
    "getMessage"(0) => |exc, _| get_attr(exc, c"_msg"), GET_MESSAGE_DOC;
    "getException"(0) => |exc, _| get_attr(exc, c"_exception"),
        GET_EXCEPTION_DOC;
};

/// Type descriptor for `exi.sax.SAXException`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    str_fn: getter!(message),
    base_type: core::ptr::null(),
    new_kw_names: keywords!("msg", "exception"),
    methods: METHODS.as_ptr(),
    ..subclass(c"SAXException", c"exi.sax.SAXException", DOC)
};
