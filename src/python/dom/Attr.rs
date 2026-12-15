use core::ffi::{c_char, c_void};
use core::ptr;

use crate::dom::NodeKind;

use crate::python::ffi::{
    ExiPyErr, ExiPyMethodDef, ExiPyPropDef, ExiPyResult, ExiPyTypeDef,
    ExiPyVal,
};
use crate::python::sax::host::str_to_val;

use super::Node::{self, node_free, node_str};
use super::inner::{DomNodeHandle, dom_err_from_exi, qname_of, wrap_node};

static DOC: &[u8] = b"\
Attr()\n\
\n\
Represents an attribute of an Element.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<item id=\"42\"/>')\n\
    >>> attr = doc.documentElement.getAttributeNode('id')\n\
    >>> attr.name\n\
    'id'\n\
    >>> attr.value\n\
    '42'\n\
    >>> attr.ownerElement.tagName\n\
    'item'\n\0";

unsafe extern "C" fn attr_new(
    _argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    ExiPyResult::err(
        ExiPyErr::TypeError,
        b"use Document.createAttribute() to create Attr nodes\0",
    )
}

unsafe extern "C" fn attr_name_get(handle: *const c_void) -> ExiPyResult {
    unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        let inner = h.doc.borrow();
        ExiPyResult::ok(str_to_val(&qname_of(inner.doc(), h.node)))
    }
}

unsafe extern "C" fn attr_value_get(handle: *const c_void) -> ExiPyResult {
    unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        let inner = h.doc.borrow();
        ExiPyResult::ok(str_to_val(&inner.doc().content(h.node)))
    }
}

unsafe extern "C" fn attr_value_set(
    handle: *mut c_void,
    val: *const ExiPyVal,
) -> ExiPyResult {
    unsafe {
        let Some(s) = (*val).as_utf8() else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"Attr.value must be str\0",
            );
        };
        let h = &*handle.cast::<DomNodeHandle>();
        let mut inner = h.doc.borrow_mut();
        if let Err(e) = inner.doc_mut().set_content(h.node, s) {
            return dom_err_from_exi(e);
        }
        ExiPyResult::ok_none()
    }
}

unsafe extern "C" fn attr_specified_get(
    _handle: *const c_void,
) -> ExiPyResult {
    ExiPyResult::ok(ExiPyVal::bool(true))
}

unsafe extern "C" fn attr_owner_elem_get(
    handle: *const c_void,
) -> ExiPyResult {
    unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        let inner = h.doc.borrow();
        match inner.doc().parent(h.node) {
            Some(p) if inner.doc().kind(p) == NodeKind::Element => {
                ExiPyResult::ok(wrap_node(h.doc.clone(), p))
            }
            _ => ExiPyResult::ok_none(),
        }
    }
}

static METHODS: &[ExiPyMethodDef] = &[ExiPyMethodDef::SENTINEL];
static PROPS: &[ExiPyPropDef] = &[
    ExiPyPropDef {
        name: b"name\0".as_ptr().cast::<c_char>(),
        doc: b"Qualified name of the attribute.\0".as_ptr().cast::<c_char>(),
        get: Some(attr_name_get),
        set: None,
    },
    ExiPyPropDef {
        name: b"value\0".as_ptr().cast::<c_char>(),
        doc: b"String value of the attribute.\0".as_ptr().cast::<c_char>(),
        get: Some(attr_value_get),
        set: Some(attr_value_set),
    },
    ExiPyPropDef {
        name: b"specified\0".as_ptr().cast::<c_char>(),
        doc: b"True if this attribute was explicitly given a value.\0"
            .as_ptr()
            .cast::<c_char>(),
        get: Some(attr_specified_get),
        set: None,
    },
    ExiPyPropDef {
        name: b"ownerElement\0".as_ptr().cast::<c_char>(),
        doc: b"The Element node this attribute is attached to, or None.\0"
            .as_ptr()
            .cast::<c_char>(),
        get: Some(attr_owner_elem_get),
        set: None,
    },
    ExiPyPropDef::SENTINEL,
];

/// Type descriptor for `exi.dom.Attr`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    name: b"Attr\0".as_ptr().cast::<c_char>(),
    full_name: b"exi.dom.Attr\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(attr_new),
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
