use core::ffi::c_char;
use core::ptr;

use crate::python::ffi::{ExiPyMethodDef, ExiPyPropDef, ExiPyTypeDef};

use super::SAXException;

static DOC: &[u8] = b"\
SAXNotRecognizedException(msg, exception=None)\n\
\n\
Exception class for an unrecognized feature or property identifier.\n\
\n\
    >>> import exi.sax\n\
    >>> e = exi.sax.SAXNotRecognizedException('unknown feature')\n\
    >>> isinstance(e, exi.sax.SAXException)\n\
    True\n\
    >>> e.getMessage()\n\
    'unknown feature'\n\0";

static METHODS: &[ExiPyMethodDef] = &[ExiPyMethodDef::SENTINEL];
static PROPS: &[ExiPyPropDef] = &[ExiPyPropDef::SENTINEL];

/// Type descriptor for `exi.sax.SAXNotRecognizedException`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    name: b"SAXNotRecognizedException\0".as_ptr().cast::<c_char>(),
    full_name: b"exi.sax.SAXNotRecognizedException\0"
        .as_ptr()
        .cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: None,
    free_fn: None,
    str_fn: None,
    len_fn: None,
    contains_fn: None,
    getitem_fn: None,
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: &SAXException::TYPE_DEF,
    is_exception: true,
    basetype: true,
    init_fn: Some(SAXException::sax_exception_init),
    new_kw_names: ptr::null(),
};
