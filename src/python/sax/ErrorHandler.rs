use alloc::boxed::Box;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::python::ffi::{
    ExiPyErr, ExiPyMethodDef, ExiPyPropDef, ExiPyResult, ExiPyTypeDef,
    ExiPyVal, ExiPyValTag,
};

use super::host::raise_obj;

static DOC: &[u8] = b"\
ErrorHandler()\n\
\n\
Basic interface for SAX error handlers.\n\
\n\
    >>> import exi.sax\n\
    >>> eh = exi.sax.ErrorHandler()\n\
    >>> eh.warning(exi.sax.SAXException('minor'))\n\
    >>> eh.fatalError(exi.sax.SAXException('fatal'))\n\
    Traceback (most recent call last):\n\
        ...\n\
    exi.sax.SAXException: fatal\n\0";

static ERROR_DOC: &[u8] = b"\
error(exception)\n\n\
Handle a recoverable error by raising it.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.ErrorHandler().error(exi.sax.SAXException('recoverable'))\n\
    Traceback (most recent call last):\n\
        ...\n\
    exi.sax.SAXException: recoverable\n\0";

static FATAL_DOC: &[u8] = b"\
fatalError(exception)\n\n\
Handle a non-recoverable error by raising it.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.ErrorHandler().fatalError(exi.sax.SAXException('fatal'))\n\
    Traceback (most recent call last):\n\
        ...\n\
    exi.sax.SAXException: fatal\n\0";

static WARNING_DOC: &[u8] = b"\
warning(exception)\n\n\
Handle a warning (default is a no-op).\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.ErrorHandler().warning(exi.sax.SAXException('warn'))\n\0";

struct ErrorHandlerState;

unsafe extern "C" fn eh_new(
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    if argc != 0 {
        return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"ErrorHandler() takes 0 arguments\0",
        );
    }
    let ptr = Box::into_raw(Box::new(ErrorHandlerState));
    ExiPyResult::ok(ExiPyVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

unsafe extern "C" fn eh_free(handle: *mut c_void) {
    crate::python::ffi::guard(|| unsafe {
        if !handle.is_null() {
            drop(Box::from_raw(handle.cast::<ErrorHandlerState>()));
        }
    })
}

unsafe extern "C" fn eh_raise(
    _handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 1 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"method takes 1 argument\0",
            );
        }
        let arg = &*argv;
        if arg.tag != ExiPyValTag::PyObj || arg.ptr.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"expected an exception instance\0",
            );
        }
        raise_obj(arg.ptr)
    })
}

unsafe extern "C" fn eh_warning(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    if argc != 1 {
        return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"warning() takes 1 argument\0",
        );
    }
    ExiPyResult::ok_none()
}

static METHODS: &[ExiPyMethodDef] = &[
    ExiPyMethodDef::new(b"error\0", ERROR_DOC, eh_raise),
    ExiPyMethodDef::new(b"fatalError\0", FATAL_DOC, eh_raise),
    ExiPyMethodDef::new(b"warning\0", WARNING_DOC, eh_warning),
    ExiPyMethodDef::SENTINEL,
];

static PROPS: &[ExiPyPropDef] = &[ExiPyPropDef::SENTINEL];

/// Type descriptor for `exi.sax.ErrorHandler`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    name: c"ErrorHandler".as_ptr(),
    full_name: c"exi.sax.ErrorHandler".as_ptr(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(eh_new),
    free_fn: Some(eh_free),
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
