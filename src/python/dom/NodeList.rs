use alloc::vec::Vec;
use core::ffi::CStr;

use crate::dom::NodeId;

use crate::python::call::free;
use crate::python::ffi::{ExiPyMethodDef, ExiPyPropDef, ExiPyTypeDef};
use crate::python::value::{ExiPyErr, ExiPyVal, PyError, PyResult};

use super::inner::{DomDocInner, DomNodeHandle};

static DOC: &CStr = c"NodeList()

Ordered collection of DOM Node objects.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a><b/><c/></a>')
>>> nl = doc.documentElement.childNodes
>>> len(nl)
2
>>> nl.length
2
>>> nl[0].tagName
'b'
";

static ITEM_DOC: &CStr = c"item(index)

Return the node at 'index', or None if out of range.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a><b/></a>')
>>> doc.documentElement.childNodes.item(0).tagName
'b'
>>> doc.documentElement.childNodes.item(99) is None
True
";

static LENGTH_DOC: &CStr = c"Number of nodes in the list.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a><b/><c/></a>')
>>> doc.documentElement.childNodes.length
2
";

struct NodeListState {
    /// Any node of the document.
    doc: DomNodeHandle,
    nodes: Vec<NodeId>,
}

/// A `NodeList` of nodes in the document of `h`.
pub fn make_node_list(h: &DomNodeHandle, nodes: Vec<NodeId>) -> ExiPyVal {
    let doc = DomNodeHandle { doc: h.doc.clone(), node: h.node };
    ExiPyVal::object(NodeListState { doc, nodes }, &TYPE_DEF)
}

fn new(_: &[ExiPyVal; 0]) -> PyResult {
    let doc = DomDocInner::new_empty(c"failed to allocate NodeList")?;
    Ok(make_node_list(&doc, Vec::new()))
}

/// The place in a sequence of `len` that `seq[index]` means in Python.
pub(super) fn position(index: isize, len: usize) -> Option<usize> {
    let from_end = if index < 0 { len as isize } else { 0 };
    usize::try_from(index + from_end).ok().filter(|&i| i < len)
}

fn get_item(list: &NodeListState, key: &ExiPyVal) -> PyResult {
    let index = key.integer(c"NodeList indices must be integers")?;
    let Some(i) = position(index, list.nodes.len()) else {
        let msg = c"NodeList index out of range";
        return Err(PyError::new(ExiPyErr::IndexError, msg));
    };
    Ok(list.doc.wrap(list.nodes[i]))
}

fn item(
    list: &NodeListState,
    [index]: &[ExiPyVal; 1],
) -> PyResult<Option<ExiPyVal>> {
    let index = index.integer(c"item() index must be an int")?;
    let node = usize::try_from(index).ok().and_then(|i| list.nodes.get(i));
    Ok(node.map(|&n| list.doc.wrap(n)))
}

fn length(list: &NodeListState) -> isize {
    list.nodes.len() as isize
}

static METHODS: &[ExiPyMethodDef] = methods! {
    "item"(1) => item, ITEM_DOC;
};

static PROPS: &[ExiPyPropDef] = props! {
    "length" => [length], LENGTH_DOC;
};

/// Type descriptor for `exi.dom.NodeList`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!("NodeList"(0) => new),
    free_fn: Some(free::<NodeListState>),
    len_fn: length!(length),
    getitem_fn: lookup!(get_item),
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    ..ExiPyTypeDef::new(c"NodeList", c"exi.dom.NodeList", DOC)
};
