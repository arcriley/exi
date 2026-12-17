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
use crate::python::sax::host::{HostRef, dict_set, new_dict, str_to_val};

use super::DOMException;
use super::inner::{
    DomDocInner, DomNodeHandle, qname_of, raise_dom_err, wrap_node,
};

static DOC: &[u8] = b"\
NamedNodeMap()\n\
\n\
Collection of Attr nodes on an Element, accessible by name or index.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<item id=\"1\" mode=\"fast\"/>')\n\
    >>> attrs = doc.documentElement.attributes\n\
    >>> len(attrs)\n\
    2\n\
    >>> attrs['id'].value\n\
    '1'\n\
    >>> 'mode' in attrs\n\
    True\n\0";

static LENGTH_DOC: &[u8] = b"\
Number of attributes in the map.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a x=\"1\"/>')\n\
    >>> doc.documentElement.attributes.length\n\
    1\n\0";

static ITEM_DOC: &[u8] = b"\
item(index)\n\n\
Return the Attr node at 'index', or None if out of range.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a x=\"1\"/>')\n\
    >>> doc.documentElement.attributes.item(0).name\n\
    'x'\n\0";

static GET_NAMED_DOC: &[u8] = b"\
getNamedItem(name)\n\n\
Return the Attr node with qualified name 'name', or None.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a x=\"1\"/>')\n\
    >>> doc.documentElement.attributes.getNamedItem('x').value\n\
    '1'\n\0";

static SET_NAMED_DOC: &[u8] = b"\
setNamedItem(node)\n\n\
Add or replace an Attr node on the element.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a/>')\n\
    >>> attr = doc.createAttribute('x')\n\
    >>> attr.value = '1'\n\
    >>> _ = doc.documentElement.attributes.setNamedItem(attr)\n\
    >>> doc.documentElement.getAttribute('x')\n\
    '1'\n\0";

static REMOVE_NAMED_DOC: &[u8] = b"\
removeNamedItem(name)\n\n\
Remove and return the Attr node named 'name'.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a x=\"1\"/>')\n\
    >>> removed = doc.documentElement.attributes.removeNamedItem('x')\n\
    >>> removed.value\n\
    '1'\n\0";

static GET_NAMED_NS_DOC: &[u8] = b"\
getNamedItemNS(namespaceURI, localName)\n\n\
Return the Attr node with (namespaceURI, localName), or None.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a xmlns:p=\"urn:x\" p:k=\"v\"/>')\n\
    >>> doc.documentElement.attributes.getNamedItemNS('urn:x', 'k').value\n\
    'v'\n\0";

static REMOVE_NAMED_NS_DOC: &[u8] = b"\
removeNamedItemNS(namespaceURI, localName)\n\n\
Remove and return the Attr node with (namespaceURI, localName).\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a xmlns:p=\"urn:x\" p:k=\"v\"/>')\n\
    >>> doc.documentElement.attributes.removeNamedItemNS('urn:x', 'k').value\n\
    'v'\n\0";

static KEYS_DOC: &[u8] = b"\
keys()\n\n\
Return a view of attribute names.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a x=\"1\"/>')\n\
    >>> list(doc.documentElement.attributes.keys())\n\
    ['x']\n\0";

static ITEMS_DOC: &[u8] = b"\
items()\n\n\
Return a view of (name, value) pairs.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a x=\"1\"/>')\n\
    >>> list(doc.documentElement.attributes.items())\n\
    [('x', '1')]\n\0";

static VALUES_DOC: &[u8] = b"\
values()\n\n\
Return a view of attribute values.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a x=\"1\"/>')\n\
    >>> list(doc.documentElement.attributes.values())\n\
    ['1']\n\0";

pub struct NamedNodeMapState {
    pub doc: Rc<RefCell<DomDocInner>>,
    pub element: NodeId,
}

pub fn make_named_node_map(
    doc: Rc<RefCell<DomDocInner>>,
    element: NodeId,
) -> ExiPyVal {
    let ptr = Box::into_raw(Box::new(NamedNodeMapState { doc, element }));
    ExiPyVal::obj(ptr.cast::<c_void>(), &TYPE_DEF)
}

fn find_attr_by_qname(
    doc: &crate::dom::Document<'static>,
    elem: NodeId,
    qname: &str,
) -> Option<NodeId> {
    doc.attributes(elem).find(|&a| qname_of(doc, a) == qname)
}

unsafe extern "C" fn nnm_new(
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    if argc != 0 {
        return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"NamedNodeMap() takes 0 arguments\0",
        );
    }
    let Some(doc) = DomDocInner::new_empty() else {
        return ExiPyResult::err(
            ExiPyErr::MemoryError,
            b"failed to allocate NamedNodeMap\0",
        );
    };
    let elem = doc.borrow_mut().doc_mut().new_element("empty").unwrap();
    ExiPyResult::ok(make_named_node_map(doc, elem))
}

unsafe extern "C" fn nnm_free(handle: *mut c_void) {
    crate::python::ffi::guard(|| unsafe {
        if !handle.is_null() {
            drop(Box::from_raw(handle.cast::<NamedNodeMapState>()));
        }
    })
}

unsafe extern "C" fn nnm_len(handle: *const c_void) -> isize {
    crate::python::ffi::guard(|| unsafe {
        let st = &*handle.cast::<NamedNodeMapState>();
        let inner = st.doc.borrow();
        inner.doc().attributes(st.element).count() as isize
    })
}

unsafe extern "C" fn nnm_contains(
    handle: *const c_void,
    key: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let Some(name) = (&*key).as_utf8() else {
            return ExiPyResult::ok(ExiPyVal::bool(false));
        };
        let st = &*handle.cast::<NamedNodeMapState>();
        let inner = st.doc.borrow();
        let found =
            find_attr_by_qname(inner.doc(), st.element, name).is_some();
        ExiPyResult::ok(ExiPyVal::bool(found))
    })
}

unsafe extern "C" fn nnm_getitem(
    handle: *const c_void,
    key: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let k = &*key;
        let st = &*handle.cast::<NamedNodeMapState>();
        let inner = st.doc.borrow();
        if k.tag == ExiPyValTag::Int {
            let attrs: Vec<NodeId> =
                inner.doc().attributes(st.element).collect();
            let len = attrs.len() as isize;
            let mut idx = k.int_val;
            if idx < 0 {
                idx += len;
            }
            if idx < 0 || idx >= len {
                return ExiPyResult::err(
                    ExiPyErr::IndexError,
                    b"NamedNodeMap index out of range\0",
                );
            }
            return ExiPyResult::ok(wrap_node(
                st.doc.clone(),
                attrs[idx as usize],
            ));
        }
        if let Some(name) = k.as_utf8() {
            if let Some(attr) =
                find_attr_by_qname(inner.doc(), st.element, name)
            {
                return ExiPyResult::ok(wrap_node(st.doc.clone(), attr));
            }
            return ExiPyResult::err(
                ExiPyErr::KeyError,
                b"attribute not found\0",
            );
        }
        ExiPyResult::err(ExiPyErr::TypeError, b"key must be str or int\0")
    })
}

unsafe extern "C" fn nnm_length_get(handle: *const c_void) -> ExiPyResult {
    unsafe { ExiPyResult::ok(ExiPyVal::int(nnm_len(handle))) }
}

unsafe extern "C" fn nnm_item(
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
                b"item() index must be int\0",
            );
        }
        let st = &*handle.cast::<NamedNodeMapState>();
        let inner = st.doc.borrow();
        if k.int_val < 0 {
            return ExiPyResult::ok_none();
        }
        match inner.doc().attributes(st.element).nth(k.int_val as usize) {
            Some(attr) => ExiPyResult::ok(wrap_node(st.doc.clone(), attr)),
            None => ExiPyResult::ok_none(),
        }
    })
}

unsafe extern "C" fn nnm_get_named(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 1 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"getNamedItem() takes 1 argument\0",
            );
        }
        let Some(name) = (&*argv).as_utf8() else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"expected str name\0",
            );
        };
        let st = &*handle.cast::<NamedNodeMapState>();
        let inner = st.doc.borrow();
        match find_attr_by_qname(inner.doc(), st.element, name) {
            Some(attr) => ExiPyResult::ok(wrap_node(st.doc.clone(), attr)),
            None => ExiPyResult::ok_none(),
        }
    })
}

unsafe extern "C" fn nnm_set_named(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 1 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"setNamedItem() takes 1 argument\0",
            );
        }
        let arg = &*argv;
        if !arg.has_handle(&super::Attr::TYPE_DEF) {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"expected Attr node\0",
            );
        }
        let st = &*handle.cast::<NamedNodeMapState>();
        let attr_h = &*arg.ptr.cast::<DomNodeHandle>();
        if !Rc::ptr_eq(&st.doc, &attr_h.doc) {
            return raise_dom_err(
                &DOMException::WrongDocumentErr::TYPE_DEF,
                "wrong document",
            );
        }
        let mut inner = st.doc.borrow_mut();
        if let Err(e) =
            inner.doc_mut().attach_attribute(st.element, attr_h.node)
        {
            return super::inner::dom_err_from_exi(e);
        }
        ExiPyResult::ok_none()
    })
}

unsafe extern "C" fn nnm_remove_named(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 1 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"removeNamedItem() takes 1 argument\0",
            );
        }
        let Some(name) = (&*argv).as_utf8() else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"expected str name\0",
            );
        };
        let st = &*handle.cast::<NamedNodeMapState>();
        let attr_id = {
            let inner = st.doc.borrow();
            find_attr_by_qname(inner.doc(), st.element, name)
        };
        let Some(id) = attr_id else {
            return raise_dom_err(
                &DOMException::NotFoundErr::TYPE_DEF,
                "attribute not found",
            );
        };
        let detached = {
            let mut inner = st.doc.borrow_mut();
            let val = inner.doc().content(id);
            let qn = qname_of(inner.doc(), id);
            let uri = inner
                .doc()
                .name(id)
                .map(|n| alloc::string::String::from(n.uri()));
            let local = alloc::string::String::from(inner.doc().node_name(id));
            inner.doc_mut().unlink(id);
            match uri {
                Some(ref u) if !u.is_empty() => inner
                    .doc_mut()
                    .new_attribute((u.as_str(), local.as_str()), &val),
                _ => inner.doc_mut().new_attribute(qn.as_str(), &val),
            }
        };
        match detached {
            Ok(d) => ExiPyResult::ok(wrap_node(st.doc.clone(), d)),
            Err(e) => super::inner::dom_err_from_exi(e),
        }
    })
}

unsafe extern "C" fn nnm_get_named_ns(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 2 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"getNamedItemNS() takes 2 arguments\0",
            );
        }
        let args = core::slice::from_raw_parts(argv, 2);
        let uri = if args[0].tag == ExiPyValTag::None {
            ""
        } else if let Some(s) = args[0].as_utf8() {
            s
        } else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"expected str or None for uri\0",
            );
        };
        let Some(local) = args[1].as_utf8() else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"expected str localName\0",
            );
        };
        let st = &*handle.cast::<NamedNodeMapState>();
        let inner = st.doc.borrow();
        match inner.doc().attribute_node(st.element, (uri, local)) {
            Some(attr) => ExiPyResult::ok(wrap_node(st.doc.clone(), attr)),
            None => ExiPyResult::ok_none(),
        }
    })
}

unsafe extern "C" fn nnm_remove_named_ns(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 2 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"removeNamedItemNS() takes 2 arguments\0",
            );
        }
        let args = core::slice::from_raw_parts(argv, 2);
        let uri = if args[0].tag == ExiPyValTag::None {
            ""
        } else if let Some(s) = args[0].as_utf8() {
            s
        } else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"expected str or None for uri\0",
            );
        };
        let Some(local) = args[1].as_utf8() else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"expected str localName\0",
            );
        };
        let st = &*handle.cast::<NamedNodeMapState>();
        let mut inner = st.doc.borrow_mut();
        let Some(id) = inner.doc().attribute_node(st.element, (uri, local))
        else {
            return raise_dom_err(
                &DOMException::NotFoundErr::TYPE_DEF,
                "attribute not found",
            );
        };
        inner.doc_mut().unlink(id);
        drop(inner);
        ExiPyResult::ok(wrap_node(st.doc.clone(), id))
    })
}

fn build_attr_dict(st: &NamedNodeMapState) -> Result<HostRef, ExiPyResult> {
    let dres = new_dict();
    if dres.err != ExiPyErr::Ok {
        return Err(dres);
    }
    let Some(dict) = HostRef::from_val(&dres.val) else {
        return Err(ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"failed to create dict\0",
        ));
    };
    let inner = st.doc.borrow();
    for a in inner.doc().attributes(st.element) {
        let k = qname_of(inner.doc(), a);
        let v = inner.doc().content(a);
        let r = dict_set(dict.as_ptr(), &str_to_val(&k), &str_to_val(&v));
        if r.err != ExiPyErr::Ok {
            return Err(r);
        }
    }
    Ok(dict)
}

unsafe extern "C" fn nnm_keys(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 0 {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"keys() takes 0 arguments\0",
            );
        }
        let st = &*handle.cast::<NamedNodeMapState>();
        match build_attr_dict(st) {
            Ok(d) => crate::python::sax::host::call_method(
                d.as_ptr(),
                b"keys\0",
                &[],
            ),
            Err(e) => e,
        }
    })
}

unsafe extern "C" fn nnm_items(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 0 {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"items() takes 0 arguments\0",
            );
        }
        let st = &*handle.cast::<NamedNodeMapState>();
        match build_attr_dict(st) {
            Ok(d) => crate::python::sax::host::call_method(
                d.as_ptr(),
                b"items\0",
                &[],
            ),
            Err(e) => e,
        }
    })
}

unsafe extern "C" fn nnm_values(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 0 {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"values() takes 0 arguments\0",
            );
        }
        let st = &*handle.cast::<NamedNodeMapState>();
        match build_attr_dict(st) {
            Ok(d) => crate::python::sax::host::call_method(
                d.as_ptr(),
                b"values\0",
                &[],
            ),
            Err(e) => e,
        }
    })
}

static METHODS: &[ExiPyMethodDef] = &[
    ExiPyMethodDef::new(b"item\0", ITEM_DOC, nnm_item),
    ExiPyMethodDef::new(b"getNamedItem\0", GET_NAMED_DOC, nnm_get_named),
    ExiPyMethodDef::new(b"setNamedItem\0", SET_NAMED_DOC, nnm_set_named),
    ExiPyMethodDef::new(
        b"removeNamedItem\0",
        REMOVE_NAMED_DOC,
        nnm_remove_named,
    ),
    ExiPyMethodDef::new(
        b"getNamedItemNS\0",
        GET_NAMED_NS_DOC,
        nnm_get_named_ns,
    ),
    ExiPyMethodDef::new(b"setNamedItemNS\0", SET_NAMED_DOC, nnm_set_named),
    ExiPyMethodDef::new(
        b"removeNamedItemNS\0",
        REMOVE_NAMED_NS_DOC,
        nnm_remove_named_ns,
    ),
    ExiPyMethodDef::new(b"keys\0", KEYS_DOC, nnm_keys),
    ExiPyMethodDef::new(b"items\0", ITEMS_DOC, nnm_items),
    ExiPyMethodDef::new(b"values\0", VALUES_DOC, nnm_values),
    ExiPyMethodDef::SENTINEL,
];

static PROPS: &[ExiPyPropDef] = &[
    ExiPyPropDef {
        name: c"length".as_ptr(),
        doc: LENGTH_DOC.as_ptr().cast::<c_char>(),
        get: Some(nnm_length_get),
        set: None,
    },
    ExiPyPropDef::SENTINEL,
];

/// Type descriptor for `exi.dom.NamedNodeMap`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    name: c"NamedNodeMap".as_ptr(),
    full_name: c"exi.dom.NamedNodeMap".as_ptr(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(nnm_new),
    free_fn: Some(nnm_free),
    str_fn: None,
    len_fn: Some(nnm_len),
    contains_fn: Some(nnm_contains),
    getitem_fn: Some(nnm_getitem),
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: ptr::null(),
    is_exception: false,
    basetype: true,
    init_fn: None,
    new_kw_names: ptr::null(),
};
