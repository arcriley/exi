use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::dom::{NodeId, NodeKind};

use crate::python::ffi::{
    ExiPyErr, ExiPyKwName, ExiPyMethodDef, ExiPyPropDef, ExiPyResult,
    ExiPyTypeDef, ExiPyVal, ExiPyValTag,
};
use crate::python::sax::host::str_to_val;

use super::DOMException;
use super::NamedNodeMap::make_named_node_map;
use super::NodeList::make_node_list;
use super::inner::{
    DomNodeHandle, dom_err_from_exi, qname_of, raise_dom_err, wrap_node,
};

pub const ELEMENT_NODE: isize = 1;
pub const ATTRIBUTE_NODE: isize = 2;
pub const TEXT_NODE: isize = 3;
pub const CDATA_SECTION_NODE: isize = 4;
pub const ENTITY_REFERENCE_NODE: isize = 5;
pub const ENTITY_NODE: isize = 6;
pub const PROCESSING_INSTRUCTION_NODE: isize = 7;
pub const COMMENT_NODE: isize = 8;
pub const DOCUMENT_NODE: isize = 9;
pub const DOCUMENT_TYPE_NODE: isize = 10;
pub const DOCUMENT_FRAGMENT_NODE: isize = 11;
pub const NOTATION_NODE: isize = 12;

static DOC: &[u8] = b"\
Node()\n\
\n\
Base class for all DOM nodes.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a>hello</a>')\n\
    >>> root = doc.documentElement\n\
    >>> root.nodeType == exi.dom.ELEMENT_NODE\n\
    True\n\
    >>> root.firstChild.nodeValue\n\
    'hello'\n\0";

static HAS_CHILD_DOC: &[u8] = b"\
hasChildNodes()\n\n\
Return True if this node has any children.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a><b/></a>')\n\
    >>> doc.documentElement.hasChildNodes()\n\
    True\n\0";

static HAS_ATTRS_DOC: &[u8] = b"\
hasAttributes()\n\n\
Return True if this node has any attributes.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a x=\"1\"/>')\n\
    >>> doc.documentElement.hasAttributes()\n\
    True\n\0";

static APPEND_DOC: &[u8] = b"\
appendChild(newChild)\n\n\
Add newChild to the end of the list of children of this node.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.Document()\n\
    >>> root = doc.createElement('root')\n\
    >>> _ = doc.appendChild(root)\n\
    >>> _ = root.appendChild(doc.createElement('item'))\n\
    >>> doc.toxml()\n\
    '<root><item/></root>'\n\0";

static INSERT_BEFORE_DOC: &[u8] = b"\
insertBefore(newChild, refChild)\n\n\
Insert newChild before existing child refChild (or append if refChild is None).\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a><c/></a>')\n\
    >>> root = doc.documentElement\n\
    >>> _ = root.insertBefore(doc.createElement('b'), root.firstChild)\n\
    >>> doc.toxml()\n\
    '<a><b/><c/></a>'\n\0";

static REMOVE_CHILD_DOC: &[u8] = b"\
removeChild(oldChild)\n\n\
Remove oldChild from the list of children and return it.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a><b/></a>')\n\
    >>> removed = doc.documentElement.removeChild(doc.documentElement.firstChild)\n\
    >>> removed.tagName\n\
    'b'\n\0";

static REPLACE_CHILD_DOC: &[u8] = b"\
replaceChild(newChild, oldChild)\n\n\
Replace oldChild with newChild and return oldChild.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a><b/></a>')\n\
    >>> root = doc.documentElement\n\
    >>> _ = root.replaceChild(doc.createElement('c'), root.firstChild)\n\
    >>> doc.toxml()\n\
    '<a><c/></a>'\n\0";

static CLONE_DOC: &[u8] = b"\
cloneNode(deep=False)\n\n\
Return a duplicate of this node (deeply if deep=True).\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a><b>hi</b></a>')\n\
    >>> c = doc.documentElement.cloneNode(True)\n\
    >>> c.toxml()\n\
    '<a><b>hi</b></a>'\n\0";

static NORMALIZE_DOC: &[u8] = b"\
normalize()\n\n\
Merge adjacent Text nodes under this node.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.Document()\n\
    >>> r = doc.createElement('r')\n\
    >>> _ = r.appendChild(doc.createTextNode('a'))\n\
    >>> _ = r.appendChild(doc.createTextNode('b'))\n\
    >>> r.normalize()\n\
    >>> len(r.childNodes)\n\
    1\n\
    >>> r.firstChild.data\n\
    'ab'\n\0";

static IS_SAME_DOC: &[u8] = b"\
isSameNode(other)\n\n\
Return True if other refers to the same underlying DOM node.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a/>')\n\
    >>> doc.documentElement.isSameNode(doc.firstChild)\n\
    True\n\0";

static TOXML_DOC: &[u8] = b"\
toxml(encoding=None)\n\n\
Serialize this node and its descendants to XML.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a x=\"1\">hi</a>')\n\
    >>> doc.documentElement.toxml()\n\
    '<a x=\"1\">hi</a>'\n\0";

static TOPRETTYXML_DOC: &[u8] = b"\
toprettyxml(indent='\\t', newl='\\n', encoding=None)\n\n\
Serialize this node to pretty-printed XML.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a><b/></a>')\n\
    >>> '  <b/>' in doc.toprettyxml(indent='  ')\n\
    True\n\0";

static UNLINK_DOC: &[u8] = b"\
unlink()\n\n\
Unlink this node from its parent.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.parseString('<a><b/></a>')\n\
    >>> b = doc.documentElement.firstChild\n\
    >>> b.unlink()\n\
    >>> doc.toxml()\n\
    '<a/>'\n\0";

static KW_CLONE: &[ExiPyKwName] =
    &[ExiPyKwName::from_bytes(b"deep\0"), ExiPyKwName::NULL];
static KW_TOXML: &[ExiPyKwName] =
    &[ExiPyKwName::from_bytes(b"encoding\0"), ExiPyKwName::NULL];
static KW_TOPRETTY: &[ExiPyKwName] = &[
    ExiPyKwName::from_bytes(b"indent\0"),
    ExiPyKwName::from_bytes(b"newl\0"),
    ExiPyKwName::from_bytes(b"encoding\0"),
    ExiPyKwName::NULL,
];

pub(crate) unsafe extern "C" fn node_free(handle: *mut c_void) {
    crate::python::ffi::guard(|| unsafe {
        if !handle.is_null() {
            drop(Box::from_raw(handle.cast::<DomNodeHandle>()));
        }
    })
}

pub(crate) unsafe extern "C" fn node_str(
    handle: *const c_void,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        let inner = h.doc.borrow();
        let d = inner.doc();
        let desc = match d.kind(h.node) {
            NodeKind::Document => String::from("<DOM Document>"),
            NodeKind::Element => {
                format!("<DOM Element: {}>", qname_of(d, h.node))
            }
            NodeKind::Attribute => {
                format!("<DOM Attr: {}>", qname_of(d, h.node))
            }
            NodeKind::Text => {
                format!("<DOM Text node {:?}>", d.content(h.node))
            }
            NodeKind::Comment => {
                format!("<DOM Comment node {:?}>", d.content(h.node))
            }
            NodeKind::ProcessingInstruction => {
                format!("<DOM PI: {}>", d.node_name(h.node))
            }
            NodeKind::Doctype => {
                format!("<DOM DocumentType: {}>", d.node_name(h.node))
            }
            NodeKind::EntityReference => {
                format!("<DOM EntityRef: {}>", d.node_name(h.node))
            }
        };
        ExiPyResult::ok(str_to_val(&desc))
    })
}

unsafe extern "C" fn node_new(
    _argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    ExiPyResult::err(
        ExiPyErr::TypeError,
        b"Node cannot be instantiated directly\0",
    )
}

unsafe extern "C" fn node_has_child(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 0 {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"hasChildNodes() takes 0 arguments\0",
            );
        }
        let h = &*handle.cast::<DomNodeHandle>();
        let inner = h.doc.borrow();
        ExiPyResult::ok(ExiPyVal::bool(
            inner.doc().first_child(h.node).is_some(),
        ))
    })
}

unsafe extern "C" fn node_has_attrs(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 0 {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"hasAttributes() takes 0 arguments\0",
            );
        }
        let h = &*handle.cast::<DomNodeHandle>();
        let inner = h.doc.borrow();
        if inner.doc().kind(h.node) != NodeKind::Element {
            return ExiPyResult::ok(ExiPyVal::bool(false));
        }
        ExiPyResult::ok(ExiPyVal::bool(
            inner.doc().attributes(h.node).next().is_some(),
        ))
    })
}

fn check_same_doc(
    a: &DomNodeHandle,
    b: &DomNodeHandle,
) -> Result<(), ExiPyResult> {
    if !alloc::rc::Rc::ptr_eq(&a.doc, &b.doc) {
        return Err(raise_dom_err(
            &DOMException::WrongDocumentErr::TYPE_DEF,
            "node belongs to a different Document",
        ));
    }
    Ok(())
}

unsafe extern "C" fn node_append_child(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 1 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"appendChild() takes 1 argument\0",
            );
        }
        let arg = &*argv;
        if !arg.has_handle(&super::Node::TYPE_DEF) {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"appendChild() expected a Node\0",
            );
        }
        let parent = &*handle.cast::<DomNodeHandle>();
        let child = &*arg.ptr.cast::<DomNodeHandle>();
        if let Err(e) = check_same_doc(parent, child) {
            return e;
        }
        let is_frag = parent.doc.borrow().is_fragment(child.node);
        if is_frag {
            let mut inner = parent.doc.borrow_mut();
            let kids: Vec<NodeId> = inner.doc().children(child.node).collect();
            for k in kids {
                if let Err(e) = inner.doc_mut().append_child(parent.node, k) {
                    return dom_err_from_exi(e);
                }
            }
            return ExiPyResult::ok(*argv);
        }
        let mut inner = parent.doc.borrow_mut();
        if let Err(e) = inner.doc_mut().append_child(parent.node, child.node) {
            return dom_err_from_exi(e);
        }
        ExiPyResult::ok(*argv)
    })
}

unsafe extern "C" fn node_insert_before(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 2 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"insertBefore() takes 2 arguments\0",
            );
        }
        let args = core::slice::from_raw_parts(argv, 2);
        if !args[0].has_handle(&super::Node::TYPE_DEF) {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"expected Node for newChild\0",
            );
        }
        if args[1].tag == ExiPyValTag::None {
            return node_append_child(handle, 1, &args[0]);
        }
        if !args[1].has_handle(&super::Node::TYPE_DEF) {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"expected Node or None for refChild\0",
            );
        }
        let parent = &*handle.cast::<DomNodeHandle>();
        let new_c = &*args[0].ptr.cast::<DomNodeHandle>();
        let ref_c = &*args[1].ptr.cast::<DomNodeHandle>();
        if let Err(e) = check_same_doc(parent, new_c) {
            return e;
        }
        if let Err(e) = check_same_doc(parent, ref_c) {
            return e;
        }
        let mut inner = parent.doc.borrow_mut();
        if inner.doc().parent(ref_c.node) != Some(parent.node) {
            return raise_dom_err(
                &DOMException::NotFoundErr::TYPE_DEF,
                "refChild is not a child",
            );
        }
        if inner.is_fragment(new_c.node) {
            let kids: Vec<NodeId> = inner.doc().children(new_c.node).collect();
            for k in kids {
                if let Err(e) = inner.doc_mut().insert_before(ref_c.node, k) {
                    return dom_err_from_exi(e);
                }
            }
            return ExiPyResult::ok(args[0]);
        }
        if let Err(e) = inner.doc_mut().insert_before(ref_c.node, new_c.node) {
            return dom_err_from_exi(e);
        }
        ExiPyResult::ok(args[0])
    })
}

unsafe extern "C" fn node_remove_child(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 1 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"removeChild() takes 1 argument\0",
            );
        }
        let arg = &*argv;
        if !arg.has_handle(&super::Node::TYPE_DEF) {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"removeChild() expected a Node\0",
            );
        }
        let parent = &*handle.cast::<DomNodeHandle>();
        let old_c = &*arg.ptr.cast::<DomNodeHandle>();
        if let Err(e) = check_same_doc(parent, old_c) {
            return e;
        }
        let mut inner = parent.doc.borrow_mut();
        if inner.doc().parent(old_c.node) != Some(parent.node) {
            return raise_dom_err(
                &DOMException::NotFoundErr::TYPE_DEF,
                "oldChild is not a child",
            );
        }
        inner.doc_mut().unlink(old_c.node);
        ExiPyResult::ok(*argv)
    })
}

unsafe extern "C" fn node_replace_child(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 2 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"replaceChild() takes 2 arguments\0",
            );
        }
        let args = core::slice::from_raw_parts(argv, 2);
        if !args[0].has_handle(&super::Node::TYPE_DEF) {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"expected Node for newChild\0",
            );
        }
        if !args[1].has_handle(&super::Node::TYPE_DEF) {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"expected Node for oldChild\0",
            );
        }
        let parent = &*handle.cast::<DomNodeHandle>();
        let new_c = &*args[0].ptr.cast::<DomNodeHandle>();
        let old_c = &*args[1].ptr.cast::<DomNodeHandle>();
        if let Err(e) = check_same_doc(parent, new_c) {
            return e;
        }
        if let Err(e) = check_same_doc(parent, old_c) {
            return e;
        }
        let mut inner = parent.doc.borrow_mut();
        if inner.doc().parent(old_c.node) != Some(parent.node) {
            return raise_dom_err(
                &DOMException::NotFoundErr::TYPE_DEF,
                "oldChild is not a child",
            );
        }
        if let Err(e) = inner.doc_mut().replace(old_c.node, new_c.node) {
            return dom_err_from_exi(e);
        }
        ExiPyResult::ok(args[1])
    })
}

unsafe extern "C" fn node_clone(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let deep = if argc >= 1
            && !argv.is_null()
            && (*argv).tag != ExiPyValTag::Unset
        {
            match (*argv).tag {
                ExiPyValTag::Bool | ExiPyValTag::Int => (*argv).int_val != 0,
                _ => {
                    return ExiPyResult::err(
                        ExiPyErr::TypeError,
                        b"deep must be a bool\0",
                    );
                }
            }
        } else {
            false
        };
        let h = &*handle.cast::<DomNodeHandle>();
        let res = h.doc.borrow_mut().doc_mut().copy(h.node, deep);
        match res {
            Ok(cloned) => ExiPyResult::ok(wrap_node(h.doc.clone(), cloned)),
            Err(e) => dom_err_from_exi(e),
        }
    })
}

/// Merged and empty Text nodes are unlinked, not freed: Python may
/// still hold them.
fn normalize_rec(doc: &mut crate::dom::Document<'static>, node: NodeId) {
    let kids: Vec<NodeId> = doc.children(node).collect();
    let mut prev_text: Option<(NodeId, String)> = None;
    for k in kids {
        match doc.kind(k) {
            NodeKind::Text => {
                let text = doc.content(k);
                if text.is_empty() {
                    doc.unlink(k);
                    continue;
                }
                if let Some((pid, ref mut acc)) = prev_text {
                    acc.push_str(&text);
                    let _ = doc.set_content(pid, acc);
                    doc.unlink(k);
                } else {
                    prev_text = Some((k, text));
                }
            }
            NodeKind::Element => {
                prev_text = None;
                normalize_rec(doc, k);
            }
            _ => {
                prev_text = None;
            }
        }
    }
}

unsafe extern "C" fn node_normalize(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 0 {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"normalize() takes 0 arguments\0",
            );
        }
        let h = &*handle.cast::<DomNodeHandle>();
        let mut inner = h.doc.borrow_mut();
        normalize_rec(inner.doc_mut(), h.node);
        ExiPyResult::ok_none()
    })
}

unsafe extern "C" fn node_is_same(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 1 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"isSameNode() takes 1 argument\0",
            );
        }
        let arg = &*argv;
        if !arg.has_handle(&super::Node::TYPE_DEF) {
            return ExiPyResult::ok(ExiPyVal::bool(false));
        }
        let a = &*handle.cast::<DomNodeHandle>();
        let b = &*arg.ptr.cast::<DomNodeHandle>();
        ExiPyResult::ok(ExiPyVal::bool(
            alloc::rc::Rc::ptr_eq(&a.doc, &b.doc) && a.node == b.node,
        ))
    })
}

pub(crate) fn serialize_node_xml(
    doc: &crate::dom::Document<'static>,
    id: NodeId,
) -> Result<String, crate::Error> {
    if doc.kind(id) == NodeKind::Document {
        return doc.to_xml();
    }
    let mut w = crate::xml::XmlWriter::new(
        Vec::new(),
        crate::xml::XmlWriterConfig::new()
            .prefixes(crate::xml::PrefixPolicy::FromEvents)
            .fragment(true),
    );
    let mut src = doc.subtree_events(id);
    crate::transcode(&mut src, &mut w)?;
    let bytes = w.into_sink();
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

unsafe extern "C" fn node_toxml(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let encoding = if argc >= 1
            && !argv.is_null()
            && (*argv).tag != ExiPyValTag::Unset
        {
            match (*argv).tag {
                ExiPyValTag::None => None,
                ExiPyValTag::Str | ExiPyValTag::Bytes => {
                    (*argv).as_utf8().map(String::from)
                }
                _ => {
                    return ExiPyResult::err(
                        ExiPyErr::TypeError,
                        b"encoding must be str or None\0",
                    );
                }
            }
        } else {
            None
        };
        let h = &*handle.cast::<DomNodeHandle>();
        let inner = h.doc.borrow();
        let xml = match serialize_node_xml(inner.doc(), h.node) {
            Ok(s) => s,
            Err(e) => return dom_err_from_exi(e),
        };
        if let Some(enc) = encoding {
            let out = if inner.doc().kind(h.node) == NodeKind::Document {
                format!("<?xml version=\"1.0\" encoding=\"{}\" ?>{}", enc, xml)
            } else {
                xml
            };
            let bytes = crate::python::ffi::ExiPyStr::from_string(out);
            return ExiPyResult::ok(ExiPyVal {
                tag: ExiPyValTag::Bytes,
                int_val: 0,
                ptr: bytes.ptr.cast::<c_void>(),
                len: bytes.len,
                cap: bytes.cap,
                type_def: ptr::null(),
            });
        }
        ExiPyResult::ok(str_to_val(&xml))
    })
}

fn pretty_write(
    doc: &crate::dom::Document<'static>,
    id: NodeId,
    indent: &str,
    newl: &str,
    depth: usize,
    out: &mut String,
) {
    match doc.kind(id) {
        NodeKind::Document => {
            for k in doc.children(id) {
                pretty_write(doc, k, indent, newl, 0, out);
            }
        }
        NodeKind::Element => {
            for _ in 0..depth {
                out.push_str(indent);
            }
            out.push('<');
            out.push_str(&qname_of(doc, id));
            for (p, u) in doc.namespaces(id) {
                match p {
                    Some(pr) => {
                        out.push_str(" xmlns:");
                        out.push_str(pr);
                        out.push_str("=\"");
                        out.push_str(u);
                        out.push('"');
                    }
                    None => {
                        out.push_str(" xmlns=\"");
                        out.push_str(u);
                        out.push('"');
                    }
                }
            }
            for a in doc.attributes(id) {
                out.push(' ');
                out.push_str(&qname_of(doc, a));
                out.push_str("=\"");
                out.push_str(&doc.content(a));
                out.push('"');
            }
            let kids: Vec<NodeId> = doc.children(id).collect();
            if kids.is_empty() {
                out.push_str("/>");
                out.push_str(newl);
            } else if kids.len() == 1 && doc.kind(kids[0]) == NodeKind::Text {
                out.push('>');
                out.push_str(&doc.content(kids[0]));
                out.push_str("</");
                out.push_str(&qname_of(doc, id));
                out.push('>');
                out.push_str(newl);
            } else {
                out.push('>');
                out.push_str(newl);
                for k in kids {
                    if doc.kind(k) == NodeKind::Text && doc.is_blank(k) {
                        continue;
                    }
                    pretty_write(doc, k, indent, newl, depth + 1, out);
                }
                for _ in 0..depth {
                    out.push_str(indent);
                }
                out.push_str("</");
                out.push_str(&qname_of(doc, id));
                out.push('>');
                out.push_str(newl);
            }
        }
        NodeKind::Text => {
            for _ in 0..depth {
                out.push_str(indent);
            }
            out.push_str(&doc.content(id));
            out.push_str(newl);
        }
        NodeKind::Comment => {
            for _ in 0..depth {
                out.push_str(indent);
            }
            out.push_str("<!--");
            out.push_str(&doc.content(id));
            out.push_str("-->");
            out.push_str(newl);
        }
        NodeKind::ProcessingInstruction => {
            for _ in 0..depth {
                out.push_str(indent);
            }
            out.push_str("<?");
            out.push_str(doc.node_name(id));
            let data = doc.content(id);
            if !data.is_empty() {
                out.push(' ');
                out.push_str(&data);
            }
            out.push_str("?>");
            out.push_str(newl);
        }
        _ => {}
    }
}

unsafe extern "C" fn node_toprettyxml(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let args = if argc > 0 && !argv.is_null() {
            core::slice::from_raw_parts(argv, argc)
        } else {
            &[]
        };
        let indent = if !args.is_empty() && args[0].tag != ExiPyValTag::Unset {
            args[0].as_utf8().unwrap_or("\t")
        } else {
            "\t"
        };
        let newl = if args.len() >= 2 && args[1].tag != ExiPyValTag::Unset {
            args[1].as_utf8().unwrap_or("\n")
        } else {
            "\n"
        };
        let encoding = if args.len() >= 3
            && args[2].tag != ExiPyValTag::Unset
            && args[2].tag != ExiPyValTag::None
        {
            args[2].as_utf8()
        } else {
            None
        };

        let h = &*handle.cast::<DomNodeHandle>();
        let inner = h.doc.borrow();
        let mut out = String::new();
        if inner.doc().kind(h.node) == NodeKind::Document {
            if let Some(enc) = encoding {
                out.push_str(&format!(
                    "<?xml version=\"1.0\" encoding=\"{}\" ?>{}",
                    enc, newl
                ));
            } else {
                out.push_str(&format!("<?xml version=\"1.0\" ?>{}", newl));
            }
        }
        pretty_write(inner.doc(), h.node, indent, newl, 0, &mut out);
        if encoding.is_some() {
            let bytes = crate::python::ffi::ExiPyStr::from_string(out);
            return ExiPyResult::ok(ExiPyVal {
                tag: ExiPyValTag::Bytes,
                int_val: 0,
                ptr: bytes.ptr.cast::<c_void>(),
                len: bytes.len,
                cap: bytes.cap,
                type_def: ptr::null(),
            });
        }
        ExiPyResult::ok(str_to_val(&out))
    })
}

unsafe extern "C" fn node_unlink(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 0 {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"unlink() takes 0 arguments\0",
            );
        }
        let h = &*handle.cast::<DomNodeHandle>();
        h.doc.borrow_mut().doc_mut().unlink(h.node);
        ExiPyResult::ok_none()
    })
}

// Properties
unsafe extern "C" fn prop_node_type(handle: *const c_void) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        let inner = h.doc.borrow();
        if inner.is_fragment(h.node) {
            return ExiPyResult::ok(ExiPyVal::int(DOCUMENT_FRAGMENT_NODE));
        }
        let t = match inner.doc().kind(h.node) {
            NodeKind::Element => ELEMENT_NODE,
            NodeKind::Attribute => ATTRIBUTE_NODE,
            NodeKind::Text => TEXT_NODE,
            NodeKind::ProcessingInstruction => PROCESSING_INSTRUCTION_NODE,
            NodeKind::Comment => COMMENT_NODE,
            NodeKind::Document => DOCUMENT_NODE,
            NodeKind::Doctype => DOCUMENT_TYPE_NODE,
            NodeKind::EntityReference => ENTITY_REFERENCE_NODE,
        };
        ExiPyResult::ok(ExiPyVal::int(t))
    })
}

unsafe extern "C" fn prop_node_name(handle: *const c_void) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        let inner = h.doc.borrow();
        if inner.is_fragment(h.node) {
            return ExiPyResult::ok(ExiPyVal::static_str(
                "#document-fragment",
            ));
        }
        let d = inner.doc();
        let name = match d.kind(h.node) {
            NodeKind::Document => String::from("#document"),
            NodeKind::Text => String::from("#text"),
            NodeKind::Comment => String::from("#comment"),
            NodeKind::Element | NodeKind::Attribute => qname_of(d, h.node),
            _ => String::from(d.node_name(h.node)),
        };
        ExiPyResult::ok(str_to_val(&name))
    })
}

unsafe extern "C" fn prop_node_value_get(
    handle: *const c_void,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        let inner = h.doc.borrow();
        let d = inner.doc();
        match d.kind(h.node) {
            NodeKind::Text
            | NodeKind::Comment
            | NodeKind::ProcessingInstruction
            | NodeKind::Attribute => {
                ExiPyResult::ok(str_to_val(&d.content(h.node)))
            }
            _ => ExiPyResult::ok_none(),
        }
    })
}

unsafe extern "C" fn prop_node_value_set(
    handle: *mut c_void,
    val: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let Some(s) = (*val).as_utf8() else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"nodeValue must be str\0",
            );
        };
        let h = &*handle.cast::<DomNodeHandle>();
        let mut inner = h.doc.borrow_mut();
        if let Err(e) = inner.doc_mut().set_content(h.node, s) {
            return dom_err_from_exi(e);
        }
        ExiPyResult::ok_none()
    })
}

unsafe extern "C" fn prop_parent(handle: *const c_void) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        let p = h.doc.borrow().doc().parent(h.node);
        match p {
            Some(id) => ExiPyResult::ok(wrap_node(h.doc.clone(), id)),
            None => ExiPyResult::ok_none(),
        }
    })
}

unsafe extern "C" fn prop_child_nodes(handle: *const c_void) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        let kids: Vec<NodeId> =
            h.doc.borrow().doc().children(h.node).collect();
        ExiPyResult::ok(make_node_list(h.doc.clone(), kids))
    })
}

unsafe extern "C" fn prop_first_child(handle: *const c_void) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        match h.doc.borrow().doc().first_child(h.node) {
            Some(id) => ExiPyResult::ok(wrap_node(h.doc.clone(), id)),
            None => ExiPyResult::ok_none(),
        }
    })
}

unsafe extern "C" fn prop_last_child(handle: *const c_void) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        match h.doc.borrow().doc().last_child(h.node) {
            Some(id) => ExiPyResult::ok(wrap_node(h.doc.clone(), id)),
            None => ExiPyResult::ok_none(),
        }
    })
}

unsafe extern "C" fn prop_prev_sibling(handle: *const c_void) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        match h.doc.borrow().doc().prev_sibling(h.node) {
            Some(id) => ExiPyResult::ok(wrap_node(h.doc.clone(), id)),
            None => ExiPyResult::ok_none(),
        }
    })
}

unsafe extern "C" fn prop_next_sibling(handle: *const c_void) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        match h.doc.borrow().doc().next_sibling(h.node) {
            Some(id) => ExiPyResult::ok(wrap_node(h.doc.clone(), id)),
            None => ExiPyResult::ok_none(),
        }
    })
}

unsafe extern "C" fn prop_attributes(handle: *const c_void) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        let is_elem = {
            let inner = h.doc.borrow();
            !inner.is_fragment(h.node)
                && inner.doc().kind(h.node) == NodeKind::Element
        };
        if is_elem {
            ExiPyResult::ok(make_named_node_map(h.doc.clone(), h.node))
        } else {
            ExiPyResult::ok_none()
        }
    })
}

unsafe extern "C" fn prop_owner_document(
    handle: *const c_void,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        let doc_id = h.doc.borrow().doc().document_node();
        if h.node == doc_id {
            return ExiPyResult::ok_none();
        }
        ExiPyResult::ok(wrap_node(h.doc.clone(), doc_id))
    })
}

unsafe extern "C" fn prop_namespace_uri(handle: *const c_void) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        let inner = h.doc.borrow();
        match inner.doc().name(h.node) {
            Some(n) if !n.uri().is_empty() => {
                ExiPyResult::ok(str_to_val(n.uri()))
            }
            _ => ExiPyResult::ok_none(),
        }
    })
}

unsafe extern "C" fn prop_prefix(handle: *const c_void) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        let inner = h.doc.borrow();
        match inner.doc().name(h.node).and_then(|n| n.prefix()) {
            Some(p) if !p.is_empty() => ExiPyResult::ok(str_to_val(p)),
            _ => ExiPyResult::ok_none(),
        }
    })
}

unsafe extern "C" fn prop_local_name(handle: *const c_void) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        let h = &*handle.cast::<DomNodeHandle>();
        let inner = h.doc.borrow();
        match inner.doc().name(h.node) {
            Some(n) => ExiPyResult::ok(str_to_val(n.local_name())),
            None => ExiPyResult::ok_none(),
        }
    })
}

static METHODS: &[ExiPyMethodDef] = &[
    ExiPyMethodDef::new(b"hasChildNodes\0", HAS_CHILD_DOC, node_has_child),
    ExiPyMethodDef::new(b"hasAttributes\0", HAS_ATTRS_DOC, node_has_attrs),
    ExiPyMethodDef::new(b"appendChild\0", APPEND_DOC, node_append_child),
    ExiPyMethodDef::new(
        b"insertBefore\0",
        INSERT_BEFORE_DOC,
        node_insert_before,
    ),
    ExiPyMethodDef::new(b"removeChild\0", REMOVE_CHILD_DOC, node_remove_child),
    ExiPyMethodDef::new(
        b"replaceChild\0",
        REPLACE_CHILD_DOC,
        node_replace_child,
    ),
    ExiPyMethodDef::with_kwargs(
        b"cloneNode\0",
        CLONE_DOC,
        node_clone,
        KW_CLONE,
    ),
    ExiPyMethodDef::new(b"normalize\0", NORMALIZE_DOC, node_normalize),
    ExiPyMethodDef::new(b"isSameNode\0", IS_SAME_DOC, node_is_same),
    ExiPyMethodDef::with_kwargs(b"toxml\0", TOXML_DOC, node_toxml, KW_TOXML),
    ExiPyMethodDef::with_kwargs(
        b"toprettyxml\0",
        TOPRETTYXML_DOC,
        node_toprettyxml,
        KW_TOPRETTY,
    ),
    ExiPyMethodDef::new(b"unlink\0", UNLINK_DOC, node_unlink),
    ExiPyMethodDef::SENTINEL,
];

static PROPS: &[ExiPyPropDef] = &[
    ExiPyPropDef {
        name: c"nodeType".as_ptr(),
        doc: c"Integer constant identifying the type of this node.".as_ptr(),
        get: Some(prop_node_type),
        set: None,
    },
    ExiPyPropDef {
        name: c"nodeName".as_ptr(),
        doc: c"Name of this node, depending on its type.".as_ptr(),
        get: Some(prop_node_name),
        set: None,
    },
    ExiPyPropDef {
        name: c"nodeValue".as_ptr(),
        doc: c"Value of this node, depending on its type.".as_ptr(),
        get: Some(prop_node_value_get),
        set: Some(prop_node_value_set),
    },
    ExiPyPropDef {
        name: c"parentNode".as_ptr(),
        doc: c"Parent of this node, or None.".as_ptr(),
        get: Some(prop_parent),
        set: None,
    },
    ExiPyPropDef {
        name: c"childNodes".as_ptr(),
        doc: c"NodeList of all children of this node.".as_ptr(),
        get: Some(prop_child_nodes),
        set: None,
    },
    ExiPyPropDef {
        name: c"firstChild".as_ptr(),
        doc: c"First child of this node, or None.".as_ptr(),
        get: Some(prop_first_child),
        set: None,
    },
    ExiPyPropDef {
        name: c"lastChild".as_ptr(),
        doc: c"Last child of this node, or None.".as_ptr(),
        get: Some(prop_last_child),
        set: None,
    },
    ExiPyPropDef {
        name: c"previousSibling".as_ptr(),
        doc: c"Node immediately preceding this node, or None.".as_ptr(),
        get: Some(prop_prev_sibling),
        set: None,
    },
    ExiPyPropDef {
        name: c"nextSibling".as_ptr(),
        doc: c"Node immediately following this node, or None.".as_ptr(),
        get: Some(prop_next_sibling),
        set: None,
    },
    ExiPyPropDef {
        name: c"attributes".as_ptr(),
        doc: c"NamedNodeMap of attributes for Element nodes, else None.".as_ptr(),
        get: Some(prop_attributes),
        set: None,
    },
    ExiPyPropDef {
        name: c"ownerDocument".as_ptr(),
        doc: c"The Document object associated with this node.".as_ptr(),
        get: Some(prop_owner_document),
        set: None,
    },
    ExiPyPropDef {
        name: c"namespaceURI".as_ptr(),
        doc: c"The namespace URI of this node, or None.".as_ptr(),
        get: Some(prop_namespace_uri),
        set: None,
    },
    ExiPyPropDef {
        name: c"prefix".as_ptr(),
        doc: c"The namespace prefix of this node, or None.".as_ptr(),
        get: Some(prop_prefix),
        set: None,
    },
    ExiPyPropDef {
        name: c"localName".as_ptr(),
        doc: c"The local part of the qualified name of this node, or None.".as_ptr(),
        get: Some(prop_local_name),
        set: None,
    },
    ExiPyPropDef::SENTINEL,
];

/// Type descriptor for `exi.dom.Node`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    name: c"Node".as_ptr(),
    full_name: c"exi.dom.Node".as_ptr(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(node_new),
    free_fn: Some(node_free),
    str_fn: Some(node_str),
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
