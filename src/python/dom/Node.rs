use alloc::format;
use alloc::string::String;
use core::ffi::CStr;

use crate::dom::{Document as ExiDocument, NodeId, NodeKind};

use crate::python::call::free;
use crate::python::ffi::{ExiPyMethodDef, ExiPyPropDef, ExiPyTypeDef};
use crate::python::value::{ExiPyVal, PyResult};

use super::NamedNodeMap::make_named_node_map;
use super::NodeList::make_node_list;
use super::children::{
    append_child, clone_node, insert_before, normalize, remove_child,
    replace_child,
};
use super::inner::{DomNodeHandle, qname_of};
use super::serialize::{toprettyxml, toxml};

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

static DOC: &CStr = c"Node()

Base class for all DOM nodes.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a>hello</a>')
>>> root = doc.documentElement
>>> root.nodeType == exi.dom.ELEMENT_NODE
True
>>> root.firstChild.nodeValue
'hello'
";

static HAS_CHILD_DOC: &CStr = c"hasChildNodes()

Return True if this node has any children.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a><b/></a>')
>>> doc.documentElement.hasChildNodes()
True
";

static HAS_ATTRS_DOC: &CStr = cr#"hasAttributes()

Return True if this node has any attributes.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a x="1"/>')
>>> doc.documentElement.hasAttributes()
True
"#;

static APPEND_DOC: &CStr = c"appendChild(newChild)

Add newChild to the end of the list of children of this node.

>>> import exi.dom
>>> doc = exi.dom.Document()
>>> root = doc.createElement('root')
>>> _ = doc.appendChild(root)
>>> _ = root.appendChild(doc.createElement('item'))
>>> doc.toxml()
'<root><item/></root>'
";

static INSERT_BEFORE_DOC: &CStr = c"insertBefore(newChild, refChild)

Insert newChild before existing child refChild (or append if refChild is None).

>>> import exi.dom
>>> doc = exi.dom.parseString('<a><c/></a>')
>>> root = doc.documentElement
>>> _ = root.insertBefore(doc.createElement('b'), root.firstChild)
>>> doc.toxml()
'<a><b/><c/></a>'
";

static REMOVE_CHILD_DOC: &CStr = c"removeChild(oldChild)

Remove oldChild from the list of children and return it.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a><b/></a>')
>>> removed = doc.documentElement.removeChild(doc.documentElement.firstChild)
>>> removed.tagName
'b'
";

static REPLACE_CHILD_DOC: &CStr = c"replaceChild(newChild, oldChild)

Replace oldChild with newChild and return oldChild.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a><b/></a>')
>>> root = doc.documentElement
>>> _ = root.replaceChild(doc.createElement('c'), root.firstChild)
>>> doc.toxml()
'<a><c/></a>'
";

static CLONE_DOC: &CStr = c"cloneNode(deep=False)

Return a duplicate of this node (deeply if deep=True).

>>> import exi.dom
>>> doc = exi.dom.parseString('<a><b>hi</b></a>')
>>> c = doc.documentElement.cloneNode(True)
>>> c.toxml()
'<a><b>hi</b></a>'
";

static NORMALIZE_DOC: &CStr = c"normalize()

Merge adjacent Text nodes under this node.

>>> import exi.dom
>>> doc = exi.dom.Document()
>>> r = doc.createElement('r')
>>> _ = r.appendChild(doc.createTextNode('a'))
>>> _ = r.appendChild(doc.createTextNode('b'))
>>> r.normalize()
>>> len(r.childNodes)
1
>>> r.firstChild.data
'ab'
";

static IS_SAME_DOC: &CStr = c"isSameNode(other)

Return True if other refers to the same underlying DOM node.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a/>')
>>> doc.documentElement.isSameNode(doc.firstChild)
True
";

static TOXML_DOC: &CStr = cr#"toxml(encoding=None)

Serialize this node and its descendants to XML.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a x="1">hi</a>')
>>> doc.documentElement.toxml()
'<a x="1">hi</a>'
"#;

static TOPRETTYXML_DOC: &CStr =
    cr#"toprettyxml(indent='\t', newl='\n', encoding=None)

Serialize this node to pretty-printed XML.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a><b/></a>')
>>> '  <b/>' in doc.toprettyxml(indent='  ')
True
"#;

static UNLINK_DOC: &CStr = c"unlink()

Unlink this node from its parent.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a><b/></a>')
>>> b = doc.documentElement.firstChild
>>> b.unlink()
>>> doc.toxml()
'<a/>'
";

/// What every node type shares; each adds its own constructor, methods
/// and properties.
pub const fn subtype(
    name: &'static CStr,
    full_name: &'static CStr,
    doc: &'static CStr,
) -> ExiPyTypeDef {
    ExiPyTypeDef {
        free_fn: Some(free::<DomNodeHandle>),
        str_fn: getter!(describe),
        base_type: &TYPE_DEF,
        ..ExiPyTypeDef::new(name, full_name, doc)
    }
}

/// `str(node)`.
fn describe(h: &DomNodeHandle) -> String {
    let d = h.tree();
    let name = d.node_name(h.node);
    match d.kind(h.node) {
        NodeKind::Document => "<DOM Document>".into(),
        NodeKind::Element => {
            format!("<DOM Element: {}>", qname_of(&d, h.node))
        }
        NodeKind::Attribute => format!("<DOM Attr: {}>", qname_of(&d, h.node)),
        NodeKind::Text => format!("<DOM Text node {:?}>", d.content(h.node)),
        NodeKind::Comment => {
            format!("<DOM Comment node {:?}>", d.content(h.node))
        }
        NodeKind::ProcessingInstruction => format!("<DOM PI: {name}>"),
        NodeKind::Doctype => format!("<DOM DocumentType: {name}>"),
        NodeKind::EntityReference => format!("<DOM EntityRef: {name}>"),
    }
}

fn has_attributes(h: &DomNodeHandle, _: &[ExiPyVal; 0]) -> bool {
    h.kind() == NodeKind::Element
        && h.tree().attributes(h.node).next().is_some()
}

/// Reads a `Node` argument that belongs in the document of `h`.
pub(super) fn node_arg<'a>(
    arg: &'a ExiPyVal,
    msg: &'static CStr,
) -> PyResult<&'a DomNodeHandle> {
    DomNodeHandle::arg(arg, &TYPE_DEF, msg)
}

fn is_same_node(h: &DomNodeHandle, [other]: &[ExiPyVal; 1]) -> bool {
    node_arg(other, c"").is_ok_and(|other| {
        alloc::rc::Rc::ptr_eq(&h.doc, &other.doc) && h.node == other.node
    })
}

/// The target of a processing instruction or the name of a doctype.
pub(super) fn own_name(h: &DomNodeHandle) -> String {
    h.tree().node_name(h.node).into()
}

fn node_type(h: &DomNodeHandle) -> isize {
    match h.kind() {
        _ if h.is_fragment(h.node) => DOCUMENT_FRAGMENT_NODE,
        NodeKind::Element => ELEMENT_NODE,
        NodeKind::Attribute => ATTRIBUTE_NODE,
        NodeKind::Text => TEXT_NODE,
        NodeKind::ProcessingInstruction => PROCESSING_INSTRUCTION_NODE,
        NodeKind::Comment => COMMENT_NODE,
        NodeKind::Document => DOCUMENT_NODE,
        NodeKind::Doctype => DOCUMENT_TYPE_NODE,
        NodeKind::EntityReference => ENTITY_REFERENCE_NODE,
    }
}

fn node_name(h: &DomNodeHandle) -> String {
    let d = h.tree();
    match d.kind(h.node) {
        _ if h.is_fragment(h.node) => "#document-fragment".into(),
        NodeKind::Document => "#document".into(),
        NodeKind::Text => "#text".into(),
        NodeKind::Comment => "#comment".into(),
        NodeKind::Element | NodeKind::Attribute => qname_of(&d, h.node),
        _ => d.node_name(h.node).into(),
    }
}

fn node_value(h: &DomNodeHandle) -> Option<String> {
    let d = h.tree();
    matches!(
        d.kind(h.node),
        NodeKind::Text
            | NodeKind::Comment
            | NodeKind::ProcessingInstruction
            | NodeKind::Attribute
    )
    .then(|| d.content(h.node))
}

/// Sets the text of a node, or returns `TypeError(msg)`.
pub(super) fn set_content(
    h: &DomNodeHandle,
    val: &ExiPyVal,
    msg: &'static CStr,
) -> PyResult<()> {
    h.tree_mut().set_content(h.node, val.text(msg)?)?;
    Ok(())
}

/// A property that is another node, or `None`.
pub(super) fn linked(
    h: &DomNodeHandle,
    link: impl Fn(&ExiDocument<'static>, NodeId) -> Option<NodeId>,
) -> Option<ExiPyVal> {
    link(&h.tree(), h.node).map(|node| h.wrap(node))
}

fn child_nodes(h: &DomNodeHandle) -> ExiPyVal {
    let kids = h.tree().children(h.node).collect();
    make_node_list(h, kids)
}

fn attributes(h: &DomNodeHandle) -> Option<ExiPyVal> {
    (h.kind() == NodeKind::Element && !h.is_fragment(h.node))
        .then(|| make_named_node_map(h))
}

/// A property that is part of the name of the node.
fn name_part(
    h: &DomNodeHandle,
    part: impl for<'a> Fn(crate::Name<'a>) -> Option<&'a str>,
) -> Option<String> {
    let doc = h.tree();
    doc.name(h.node).and_then(part).map(String::from)
}

fn filled(s: Option<&str>) -> Option<&str> {
    s.filter(|s| !s.is_empty())
}

static METHODS: &[ExiPyMethodDef] = methods! {
    "hasChildNodes"(0) => |h: &DomNodeHandle, _| {
        h.tree().first_child(h.node).is_some()
    }, HAS_CHILD_DOC;
    "hasAttributes"(0) => has_attributes, HAS_ATTRS_DOC;
    "appendChild"(1) => append_child, APPEND_DOC;
    "insertBefore"(2) => insert_before, INSERT_BEFORE_DOC;
    "removeChild"(1) => remove_child, REMOVE_CHILD_DOC;
    "replaceChild"(2) => replace_child, REPLACE_CHILD_DOC;
    "cloneNode"["deep"] => clone_node, CLONE_DOC;
    "normalize"(0) => |h: &DomNodeHandle, _| {
        normalize(&mut h.tree_mut(), h.node)
    }, NORMALIZE_DOC;
    "isSameNode"(1) => is_same_node, IS_SAME_DOC;
    "toxml"["encoding"] => toxml, TOXML_DOC;
    "toprettyxml"["indent", "newl", "encoding"] => toprettyxml, TOPRETTYXML_DOC;
    "unlink"(0) => |h: &DomNodeHandle, _| {
        h.tree_mut().unlink(h.node)
    }, UNLINK_DOC;
};

static PROPS: &[ExiPyPropDef] = props! {
    "nodeType" => [node_type],
        c"Integer constant identifying the type of this node.";
    "nodeName" => [node_name], c"Name of this node, depending on its type.";
    "nodeValue" => [
        node_value, |h, v| set_content(h, v, c"nodeValue must be str")
    ], c"Value of this node, depending on its type.";
    "parentNode" => [|h| linked(h, |d, n| d.parent(n))],
        c"Parent of this node, or None.";
    "childNodes" => [child_nodes], c"NodeList of all children of this node.";
    "firstChild" => [|h| linked(h, |d, n| d.first_child(n))],
        c"First child of this node, or None.";
    "lastChild" => [|h| linked(h, |d, n| d.last_child(n))],
        c"Last child of this node, or None.";
    "previousSibling" => [|h| linked(h, |d, n| d.prev_sibling(n))],
        c"Node immediately preceding this node, or None.";
    "nextSibling" => [|h| linked(h, |d, n| d.next_sibling(n))],
        c"Node immediately following this node, or None.";
    "attributes" => [attributes],
        c"NamedNodeMap of attributes for Element nodes, else None.";
    "ownerDocument" => [|h| linked(h, |d, n| {
        Some(d.document_node()).filter(|&doc| doc != n)
    })], c"The Document object associated with this node.";
    "namespaceURI" => [|h| name_part(h, |n| filled(Some(n.uri())))],
        c"The namespace URI of this node, or None.";
    "prefix" => [|h| name_part(h, |n| filled(n.prefix()))],
        c"The namespace prefix of this node, or None.";
    "localName" => [|h| name_part(h, |n| Some(n.local_name()))],
        c"The local part of the qualified name of this node, or None.";
};

/// Type descriptor for `exi.dom.Node`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!(refuse c"Node cannot be instantiated directly"),
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: core::ptr::null(),
    ..subtype(c"Node", c"exi.dom.Node", DOC)
};
