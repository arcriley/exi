use core::ffi::{c_char, c_void};
use core::ptr;

use crate::python::ffi::{
    ExiPyErr, ExiPyMethodDef, ExiPyPropDef, ExiPyResult, ExiPyTypeDef,
    ExiPyVal,
};
use crate::python::sax::host::str_to_val;

use super::Node::{self, node_free, node_str};
use super::Text::{chardata_get, chardata_set};
use super::inner::{DomNodeHandle, dom_err_from_exi};

static DOC: &[u8] = b"\
ProcessingInstruction()\n\
\n\
Represents an XML processing instruction (PI).\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.Document()\n\
    >>> pi = doc.createProcessingInstruction('xml-stylesheet', 'href=\"a.css\"')\n\
    >>> pi.target\n\
    'xml-stylesheet'\n\
    >>> pi.data\n\
    'href=\"a.css\"'\n\0";

unsafe extern "C" fn pi_new(
    _argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    ExiPyResult::err(
        ExiPyErr::TypeError,
        b"use Document.createProcessingInstruction() to create ProcessingInstruction nodes\0",
    )
}

unsafe extern "C" fn pi_target_get(handle: *const c_void) -> ExiPyResult {
    unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        let inner = h.doc.borrow();
        ExiPyResult::ok(str_to_val(inner.doc().node_name(h.node)))
    }
}

unsafe extern "C" fn pi_target_set(
    handle: *mut c_void,
    val: *const ExiPyVal,
) -> ExiPyResult {
    unsafe {
        let Some(s) = (*val).as_utf8() else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"target must be str\0",
            );
        };
        let h = &*handle.cast::<DomNodeHandle>();
        let mut inner = h.doc.borrow_mut();
        if let Err(e) = inner.doc_mut().rename(h.node, s) {
            return dom_err_from_exi(e);
        }
        ExiPyResult::ok_none()
    }
}

static METHODS: &[ExiPyMethodDef] = &[ExiPyMethodDef::SENTINEL];
static PROPS: &[ExiPyPropDef] = &[
    ExiPyPropDef {
        name: b"target\0".as_ptr().cast::<c_char>(),
        doc: b"Target of the processing instruction.\0"
            .as_ptr()
            .cast::<c_char>(),
        get: Some(pi_target_get),
        set: Some(pi_target_set),
    },
    ExiPyPropDef {
        name: b"data\0".as_ptr().cast::<c_char>(),
        doc: b"Data of the processing instruction.\0"
            .as_ptr()
            .cast::<c_char>(),
        get: Some(chardata_get),
        set: Some(chardata_set),
    },
    ExiPyPropDef::SENTINEL,
];

/// Type descriptor for `exi.dom.ProcessingInstruction`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    name: b"ProcessingInstruction\0".as_ptr().cast::<c_char>(),
    full_name: b"exi.dom.ProcessingInstruction\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(pi_new),
    free_fn: Some(node_free),
    str_fn: Some(node_str),
    len_fn: None,
    contains_fn: None,
    getitem_fn: None,
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: &Node::TYPE_DEF,
    is_exception: false,
    basetype: true,
    init_fn: None,
    new_kw_names: ptr::null(),
};
