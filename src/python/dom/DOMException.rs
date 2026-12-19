use core::ffi::{CStr, c_void};

use crate::python::ffi::ExiPyTypeDef;
use crate::python::sax::host::{message, set_attr};
use crate::python::value::{ExiPyVal, PyResult};

pub const INDEX_SIZE_ERR: isize = 1;
pub const HIERARCHY_REQUEST_ERR: isize = 3;
pub const WRONG_DOCUMENT_ERR: isize = 4;
pub const INVALID_CHARACTER_ERR: isize = 5;
pub const NOT_FOUND_ERR: isize = 8;
pub const NOT_SUPPORTED_ERR: isize = 9;
pub const INUSE_ATTRIBUTE_ERR: isize = 10;
pub const INVALID_STATE_ERR: isize = 11;
pub const SYNTAX_ERR: isize = 12;
pub const NAMESPACE_ERR: isize = 14;
pub const VALIDATION_ERR: isize = 16;

static DOC: &CStr = c"DOMException(msg='', code=0)

Base class for all DOM exceptions.

>>> import exi.dom
>>> e = exi.dom.DOMException('bad node', exi.dom.NOT_FOUND_ERR)
>>> e.code
8
>>> str(e)
'bad node'
";

/// Stores the message and the code that the Python object shows.
fn init(exc: *mut c_void, msg: &ExiPyVal, code: ExiPyVal) -> PyResult {
    let msg = msg.set().copied().unwrap_or(ExiPyVal::static_str(""));
    set_attr(exc, c"_msg", &msg)?;
    set_attr(exc, c"code", &code)
}

/// What `DOMException` and its subclasses share.
const fn exception(
    name: &'static CStr,
    full_name: &'static CStr,
    doc: &'static CStr,
) -> ExiPyTypeDef {
    ExiPyTypeDef {
        str_fn: getter!(message),
        is_exception: true,
        ..ExiPyTypeDef::new(name, full_name, doc)
    }
}

/// Type descriptor for `exi.dom.DOMException`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    init_fn: Some(
        method!("DOMException"["msg", "code"] => |exc, [msg, code]| {
            init(exc, msg, code.set().copied().unwrap_or(ExiPyVal::int(0)))
        }),
    ),
    new_kw_names: keywords!("msg", "code"),
    ..exception(c"DOMException", c"exi.dom.DOMException", DOC)
};

/// The subclasses: name, code, what raises it, and the message and code
/// number in its example.
macro_rules! subclasses {
    ($($name:ident = $code:ident, $doc:literal, $msg:literal, $n:literal;)*) => {
        $(pub mod $name {
            use super::*;
            use crate::python::call::cstr;

            pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
                init_fn: Some(method!("DOMException"["msg"] => |exc, [msg]| {
                    init(exc, msg, ExiPyVal::int($code))
                })),
                base_type: &super::TYPE_DEF,
                ..exception(
                    cstr(concat!(stringify!($name), "\0")),
                    cstr(concat!("exi.dom.", stringify!($name), "\0")),
                    cstr(concat!(
                        "DOMException raised when ", $doc,
                        ".\n\n    >>> import exi.dom\n    >>> exi.dom.",
                        stringify!($name), "('", $msg, "').code\n    ",
                        $n, "\n\0",
                    )),
                )
            };
        })*
    };
}

subclasses! {
    IndexSizeErr = INDEX_SIZE_ERR,
        "an index or size is negative or out of range", "bad index", 1;
    HierarchyRequestErr = HIERARCHY_REQUEST_ERR,
        "a node is inserted somewhere it doesn't belong", "invalid child", 3;
    WrongDocumentErr = WRONG_DOCUMENT_ERR,
        "a node is used in a different document than its owner",
        "wrong doc", 4;
    InvalidCharacterErr = INVALID_CHARACTER_ERR,
        "an invalid or illegal XML character is specified", "bad char", 5;
    NotFoundErr = NOT_FOUND_ERR,
        "a referenced node does not exist", "missing", 8;
    NotSupportedErr = NOT_SUPPORTED_ERR,
        "the implementation does not support the requested operation",
        "unsupported", 9;
    InuseAttributeErr = INUSE_ATTRIBUTE_ERR,
        "an attribute already in use is added elsewhere", "in use", 10;
    InvalidStateErr = INVALID_STATE_ERR,
        "an object is not in a valid state", "bad state", 11;
    SyntaxErr = SYNTAX_ERR,
        "an invalid or illegal string is specified", "syntax", 12;
    NamespaceErr = NAMESPACE_ERR,
        "an operation violates XML namespace rules", "bad ns", 14;
    ValidationErr = VALIDATION_ERR,
        "a schema or validation check fails", "invalid", 16;
}
