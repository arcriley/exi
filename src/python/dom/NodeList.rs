use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::dom::NodeId;

use crate::python::ffi::{
    ExiPyErr, ExiPyMethodDef, ExiPyPropDef, ExiPyResult, ExiPyTypeDef,
    ExiPyVal, ExiPyValTag,
};

use super::inner::{DomDocInner, wrap_node};

static DOC: &[u8] = b"\
NodeList()\n\
\n\
Ordered collection of DOM Node objects.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a><b/><c/></a>')\n\
    >>> nl = doc.documentElement.childNodes\n\
    >>> len(nl)\n\
    2\n\
    >>> nl.length\n\
    2\n\
    >>> nl[0].tagName\n\
    'b'\n\0";

static ITEM_DOC: &[u8] = b"\
item(index)\n\n\
Return the node at 'index', or None if out of range.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a><b/></a>')\n\
    >>> doc.documentElement.childNodes.item(0).tagName\n\
    'b'\n\
    >>> doc.documentElement.childNodes.item(99) is None\n\
    True\n\0";

static LENGTH_DOC: &[u8] = b"\
Number of nodes in the list.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a><b/><c/></a>')\n\
    >>> doc.documentElement.childNodes.length\n\
    2\n\0";

pub struct NodeListState {
    pub doc: Rc<RefCell<DomDocInner>>,
    pub nodes: Vec<NodeId>,
}

pub fn make_node_list(
    doc: Rc<RefCell<DomDocInner>>,
    nodes: Vec<NodeId>,
) -> ExiPyVal {
    let ptr = Box::into_raw(Box::new(NodeListState { doc, nodes }));
    ExiPyVal::obj(ptr.cast::<c_void>(), &TYPE_DEF)
}

unsafe extern "C" fn nl_new(
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    if argc != 0 {
        return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"NodeList() takes 0 arguments\0",
        );
    }
    let Some(doc) = DomDocInner::new_empty() else {
        return ExiPyResult::err(
            ExiPyErr::MemoryError,
            b"failed to allocate NodeList\0",
        );
    };
    ExiPyResult::ok(make_node_list(doc, Vec::new()))
}

unsafe extern "C" fn nl_free(handle: *mut c_void) {
    crate::python::ffi::guard(|| unsafe {
        if !handle.is_null() {
            drop(Box::from_raw(handle.cast::<NodeListState>()));
        }
    })
}

unsafe extern "C" fn nl_len(handle: *const c_void) -> isize {
    crate::python::ffi::guard(|| unsafe {
        let st = &*handle.cast::<NodeListState>();
        st.nodes.len() as isize
    })
}

unsafe extern "C" fn nl_getitem(
    handle: *const c_void,
    key: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let k = &*key;
        if k.tag != ExiPyValTag::Int {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"NodeList indices must be integers\0",
            );
        }
        let st = &*handle.cast::<NodeListState>();
        let len = st.nodes.len() as isize;
        let mut idx = k.int_val;
        if idx < 0 {
            idx += len;
        }
        if idx < 0 || idx >= len {
            return ExiPyResult::err(
                ExiPyErr::IndexError,
                b"NodeList index out of range\0",
            );
        }
        ExiPyResult::ok(wrap_node(st.doc.clone(), st.nodes[idx as usize]))
    })
}

unsafe extern "C" fn nl_item(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 1 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"item() takes 1 argument\0",
            );
        }
        let k = &*argv;
        if k.tag != ExiPyValTag::Int {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"item() index must be an int\0",
            );
        }
        let st = &*handle.cast::<NodeListState>();
        if k.int_val < 0 || (k.int_val as usize) >= st.nodes.len() {
            return ExiPyResult::ok_none();
        }
        ExiPyResult::ok(wrap_node(
            st.doc.clone(),
            st.nodes[k.int_val as usize],
        ))
    })
}

unsafe extern "C" fn nl_length_get(handle: *const c_void) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let st = &*handle.cast::<NodeListState>();
        ExiPyResult::ok(ExiPyVal::int(st.nodes.len() as isize))
    })
}

static METHODS: &[ExiPyMethodDef] = &[
    ExiPyMethodDef::new(b"item\0", ITEM_DOC, nl_item),
    ExiPyMethodDef::SENTINEL,
];

static PROPS: &[ExiPyPropDef] = &[
    ExiPyPropDef {
        name: c"length".as_ptr(),
        doc: LENGTH_DOC.as_ptr().cast::<c_char>(),
        get: Some(nl_length_get),
        set: None,
    },
    ExiPyPropDef::SENTINEL,
];

/// Type descriptor for `exi.dom.NodeList`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    name: c"NodeList".as_ptr(),
    full_name: c"exi.dom.NodeList".as_ptr(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(nl_new),
    free_fn: Some(nl_free),
    str_fn: None,
    len_fn: Some(nl_len),
    contains_fn: None,
    getitem_fn: Some(nl_getitem),
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: ptr::null(),
    is_exception: false,
    basetype: true,
    init_fn: None,
    new_kw_names: ptr::null(),
};
