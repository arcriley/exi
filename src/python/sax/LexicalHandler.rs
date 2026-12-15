use alloc::boxed::Box;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::python::ffi::{
    ExiPyErr, ExiPyMethodDef, ExiPyPropDef, ExiPyResult, ExiPyTypeDef,
    ExiPyVal,
};

static DOC: &[u8] = b"\
LexicalHandler()\n\
\n\
Optional SAX2 extension handler for lexical events (comments, DTD, CDATA).\n\
\n\
    >>> import exi.sax\n\
    >>> lh = exi.sax.LexicalHandler()\n\
    >>> lh.comment('a note')\n\0";

static COMMENT_DOC: &[u8] = b"\
comment(content)\n\n\
Report an XML comment anywhere in the document.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.LexicalHandler().comment('hello')\n\0";

static START_DTD_DOC: &[u8] = b"\
startDTD(name, publicId, systemId)\n\n\
Report the start of DTD declarations.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.LexicalHandler().startDTD('root', None, 'root.dtd')\n\0";

static END_DTD_DOC: &[u8] = b"\
endDTD()\n\n\
Report the end of DTD declarations.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.LexicalHandler().endDTD()\n\0";

static START_ENTITY_DOC: &[u8] = b"\
startEntity(name)\n\n\
Report the beginning of an entity.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.LexicalHandler().startEntity('ext')\n\0";

static END_ENTITY_DOC: &[u8] = b"\
endEntity(name)\n\n\
Report the end of an entity.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.LexicalHandler().endEntity('ext')\n\0";

static START_CDATA_DOC: &[u8] = b"\
startCDATA()\n\n\
Report the start of a CDATA section.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.LexicalHandler().startCDATA()\n\0";

static END_CDATA_DOC: &[u8] = b"\
endCDATA()\n\n\
Report the end of a CDATA section.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.LexicalHandler().endCDATA()\n\0";

struct LexicalHandlerState;

unsafe extern "C" fn lh_new(
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    if argc != 0 {
        return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"LexicalHandler() takes 0 arguments\0",
        );
    }
    let ptr = Box::into_raw(Box::new(LexicalHandlerState));
    ExiPyResult::ok(ExiPyVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

unsafe extern "C" fn lh_free(handle: *mut c_void) {
    unsafe {
        if !handle.is_null() {
            drop(Box::from_raw(handle.cast::<LexicalHandlerState>()));
        }
    }
}

unsafe extern "C" fn lh_noop_0(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    if argc != 0 {
        return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"method takes 0 arguments\0",
        );
    }
    ExiPyResult::ok_none()
}

unsafe extern "C" fn lh_noop_1(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    if argc != 1 {
        return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"method takes 1 argument\0",
        );
    }
    ExiPyResult::ok_none()
}

unsafe extern "C" fn lh_noop_3(
    _handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    if argc != 3 {
        return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"method takes 3 arguments\0",
        );
    }
    ExiPyResult::ok_none()
}

static METHODS: &[ExiPyMethodDef] = &[
    ExiPyMethodDef::new(b"comment\0", COMMENT_DOC, lh_noop_1),
    ExiPyMethodDef::new(b"startDTD\0", START_DTD_DOC, lh_noop_3),
    ExiPyMethodDef::new(b"endDTD\0", END_DTD_DOC, lh_noop_0),
    ExiPyMethodDef::new(b"startEntity\0", START_ENTITY_DOC, lh_noop_1),
    ExiPyMethodDef::new(b"endEntity\0", END_ENTITY_DOC, lh_noop_1),
    ExiPyMethodDef::new(b"startCDATA\0", START_CDATA_DOC, lh_noop_0),
    ExiPyMethodDef::new(b"endCDATA\0", END_CDATA_DOC, lh_noop_0),
    ExiPyMethodDef::SENTINEL,
];

static PROPS: &[ExiPyPropDef] = &[ExiPyPropDef::SENTINEL];

/// Type descriptor for `exi.sax.LexicalHandler`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    name: b"LexicalHandler\0".as_ptr().cast::<c_char>(),
    full_name: b"exi.sax.LexicalHandler\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(lh_new),
    free_fn: Some(lh_free),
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
