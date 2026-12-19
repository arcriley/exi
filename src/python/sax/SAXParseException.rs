use core::ffi::{CStr, c_void};

use crate::python::ffi::{ExiPyMethodDef, ExiPyTypeDef};
use crate::python::value::{ExiPyVal, PyError, PyResult};

use super::SAXException;
use super::host::{HostRef, call_method, get_attr, message, set_attr};

static DOC: &CStr = c"SAXParseException(msg, exception, locator)

Encapsulate an XML parse error or warning with location information.

>>> import exi.sax
>>> loc = exi.sax.Locator()
>>> e = exi.sax.SAXParseException('syntax error', None, loc)
>>> e.getMessage()
'syntax error'
>>> e.getLineNumber()
-1
";

static GET_COL_DOC: &CStr = c"getColumnNumber()

Return the column number where the exception occurred.

>>> import exi.sax
>>> exi.sax.SAXParseException('err', None, exi.sax.Locator()).getColumnNumber()
-1
";

static GET_LINE_DOC: &CStr = c"getLineNumber()

Return the line number where the exception occurred.

>>> import exi.sax
>>> exi.sax.SAXParseException('err', None, exi.sax.Locator()).getLineNumber()
-1
";

static GET_PUBLIC_DOC: &CStr = c"getPublicId()

Return the public identifier of the entity where the exception occurred.

>>> import exi.sax
>>> exi.sax.SAXParseException('err', None, exi.sax.Locator()).getPublicId() is None
True
";

static GET_SYSTEM_DOC: &CStr = c"getSystemId()

Return the system identifier of the entity where the exception occurred.

>>> import exi.sax
>>> exi.sax.SAXParseException('err', None, exi.sax.Locator()).getSystemId() is None
True
";

/// Stores where the error is, because the locator moves on.
fn init(
    exc: *mut c_void,
    [msg, cause, locator]: &[ExiPyVal; 3],
) -> PyResult<()> {
    if [msg, cause, locator].iter().any(|arg| arg.set().is_none()) {
        return Err(PyError::type_error(
            c"SAXParseException(msg, exception, locator) requires 3 arguments",
        ));
    }
    SAXException::init(exc, &[*msg, *cause])?;
    set_attr(exc, c"_locator", locator)?;
    let locator = HostRef::from_val(locator);
    for (method, attr) in [
        (c"getSystemId", c"_systemId"),
        (c"getColumnNumber", c"_colnum"),
        (c"getLineNumber", c"_linenum"),
    ] {
        let val = match &locator {
            Some(locator) => call_method(locator, method, &[])?,
            None => ExiPyVal::NONE,
        };
        set_attr(exc, attr, &val)?;
    }
    Ok(())
}

fn public_id(exc: *mut c_void, _: &[ExiPyVal; 0]) -> PyResult {
    match HostRef::from_val(&get_attr(exc, c"_locator")?) {
        Some(locator) => call_method(&locator, c"getPublicId", &[]),
        None => Ok(ExiPyVal::NONE),
    }
}

static METHODS: &[ExiPyMethodDef] = methods! {
    "getColumnNumber"(0) => |exc, _| get_attr(exc, c"_colnum"), GET_COL_DOC;
    "getLineNumber"(0) => |exc, _| get_attr(exc, c"_linenum"), GET_LINE_DOC;
    "getPublicId"(0) => public_id, GET_PUBLIC_DOC;
    "getSystemId"(0) => |exc, _| get_attr(exc, c"_systemId"), GET_SYSTEM_DOC;
};

/// Type descriptor for `exi.sax.SAXParseException`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    str_fn: getter!(message),
    init_fn: Some(method!(
        "SAXParseException"["msg", "exception", "locator"] => init
    )),
    new_kw_names: keywords!("msg", "exception", "locator"),
    methods: METHODS.as_ptr(),
    ..SAXException::subclass(
        c"SAXParseException",
        c"exi.sax.SAXParseException",
        DOC,
    )
};
