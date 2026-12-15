use alloc::boxed::Box;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::python::ffi::{
    ExiPyErr, ExiPyMethodDef, ExiPyPropDef, ExiPyResult, ExiPyTypeDef,
    ExiPyVal,
};

static DOC: &[u8] = b"\
DTDHandler()\n\
\n\
Handle DTD events (notation and unparsed entity declarations).\n\
\n\
    >>> import exi.sax\n\
    >>> dtd = exi.sax.DTDHandler()\n\
    >>> dtd.notationDecl('gif', None, 'image/gif')\n\0";

static NOTATION_DOC: &[u8] = b"\
notationDecl(name, publicId, systemId)\n\n\
Handle a notation declaration event.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.DTDHandler().notationDecl('gif', None, 'image/gif')\n\0";

static UNPARSED_DOC: &[u8] = b"\
unparsedEntityDecl(name, publicId, systemId, ndata)\n\n\
Handle an unparsed entity declaration event.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.DTDHandler().unparsedEntityDecl('logo', None, 'logo.gif', 'gif')\n\0";

struct DTDHandlerState;

unsafe extern "C" fn dtd_new(
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    if argc != 0 {
        return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"DTDHandler() takes 0 arguments\0",
        );
    }
    let ptr = Box::into_raw(Box::new(DTDHandlerState));
    ExiPyResult::ok(ExiPyVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

unsafe extern "C" fn dtd_free(handle: *mut c_void) {
    unsafe {
        if !handle.is_null() {
            drop(Box::from_raw(handle.cast::<DTDHandlerState>()));
        }
    }
}

unsafe extern "C" fn dtd_notation(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    if argc != 3 {
        return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"notationDecl() takes 3 arguments\0",
        );
    }
    ExiPyResult::ok_none()
}

unsafe extern "C" fn dtd_unparsed(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    if argc != 4 {
        return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"unparsedEntityDecl() takes 4 arguments\0",
        );
    }
    ExiPyResult::ok_none()
}

static METHODS: &[ExiPyMethodDef] = &[
    ExiPyMethodDef::new(b"notationDecl\0", NOTATION_DOC, dtd_notation),
    ExiPyMethodDef::new(b"unparsedEntityDecl\0", UNPARSED_DOC, dtd_unparsed),
    ExiPyMethodDef::SENTINEL,
];

static PROPS: &[ExiPyPropDef] = &[ExiPyPropDef::SENTINEL];

/// Type descriptor for `exi.sax.DTDHandler`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    name: b"DTDHandler\0".as_ptr().cast::<c_char>(),
    full_name: b"exi.sax.DTDHandler\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(dtd_new),
    free_fn: Some(dtd_free),
    str_fn: None,
    len_fn: None,
    contains_fn: None,
    getitem_fn: None,
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: ptr::null(),
    is_exception: false,
    basetype: true,
    init_fn: None,
    new_kw_names: ptr::null(),
};
