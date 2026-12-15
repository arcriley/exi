use core::ffi::{c_char, c_void};
use core::ptr;

use crate::python::ffi::{
    ExiPyErr, ExiPyMethodDef, ExiPyPropDef, ExiPyResult, ExiPyTypeDef,
    ExiPyVal,
};
use crate::python::sax::host::str_to_val;

use super::Node::{self, node_free, node_str};
use super::inner::DomNodeHandle;

static DOC: &[u8] = b"\
DocumentType()\n\
\n\
Represents the DOCTYPE declaration of a Document.\n\
\n\
    >>> import exi.dom\n\
    >>> impl = exi.dom.getDOMImplementation()\n\
    >>> dt = impl.createDocumentType('html', '-//W3C//DTD HTML', 'http://example.com')\n\
    >>> dt.name\n\
    'html'\n\
    >>> dt.publicId\n\
    '-//W3C//DTD HTML'\n\0";

unsafe extern "C" fn dt_new(
    _argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    ExiPyResult::err(
        ExiPyErr::TypeError,
        b"use DOMImplementation.createDocumentType() to create DocumentType nodes\0",
    )
}

unsafe extern "C" fn dt_name_get(handle: *const c_void) -> ExiPyResult {
    unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        let inner = h.doc.borrow();
        ExiPyResult::ok(str_to_val(inner.doc().node_name(h.node)))
    }
}

unsafe extern "C" fn dt_public_get(handle: *const c_void) -> ExiPyResult {
    unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        let inner = h.doc.borrow();
        let dtd = inner.doc().raw(h.node).cast::<crate::dom::raw::RawDtd>();
        let ptr = (*dtd).ExternalID;
        if ptr.is_null() {
            return ExiPyResult::ok_none();
        }
        let cstr = core::ffi::CStr::from_ptr(ptr.cast::<c_char>());
        match cstr.to_str() {
            Ok(s) if !s.is_empty() => ExiPyResult::ok(str_to_val(s)),
            _ => ExiPyResult::ok_none(),
        }
    }
}

unsafe extern "C" fn dt_system_get(handle: *const c_void) -> ExiPyResult {
    unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        let inner = h.doc.borrow();
        let dtd = inner.doc().raw(h.node).cast::<crate::dom::raw::RawDtd>();
        let ptr = (*dtd).SystemID;
        if ptr.is_null() {
            return ExiPyResult::ok_none();
        }
        let cstr = core::ffi::CStr::from_ptr(ptr.cast::<c_char>());
        match cstr.to_str() {
            Ok(s) if !s.is_empty() => ExiPyResult::ok(str_to_val(s)),
            _ => ExiPyResult::ok_none(),
        }
    }
}

static METHODS: &[ExiPyMethodDef] = &[ExiPyMethodDef::SENTINEL];
static PROPS: &[ExiPyPropDef] = &[
    ExiPyPropDef {
        name: b"name\0".as_ptr().cast::<c_char>(),
        doc: b"Name of the DTD.\0".as_ptr().cast::<c_char>(),
        get: Some(dt_name_get),
        set: None,
    },
    ExiPyPropDef {
        name: b"publicId\0".as_ptr().cast::<c_char>(),
        doc: b"Public identifier of the external subset, or None.\0"
            .as_ptr()
            .cast::<c_char>(),
        get: Some(dt_public_get),
        set: None,
    },
    ExiPyPropDef {
        name: b"systemId\0".as_ptr().cast::<c_char>(),
        doc: b"System identifier of the external subset, or None.\0"
            .as_ptr()
            .cast::<c_char>(),
        get: Some(dt_system_get),
        set: None,
    },
    ExiPyPropDef::SENTINEL,
];

/// Type descriptor for `exi.dom.DocumentType`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    name: b"DocumentType\0".as_ptr().cast::<c_char>(),
    full_name: b"exi.dom.DocumentType\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(dt_new),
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
