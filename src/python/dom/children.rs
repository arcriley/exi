//! The `Node` methods that change a list of children.

use alloc::string::String;
use alloc::vec::Vec;

use crate::dom::{Document as ExiDocument, NodeId, NodeKind};

use crate::python::value::{ExiPyVal, PyResult};

use super::DOMException;
use super::Node::node_arg;
use super::inner::{DomNodeHandle, dom_err};

fn same_doc(h: &DomNodeHandle, other: &DomNodeHandle) -> PyResult<()> {
    h.check_same_doc(other, "node belongs to a different Document")
}

/// Refuses a node that is not a child of `h`.
fn check_child(
    h: &DomNodeHandle,
    child: &DomNodeHandle,
    msg: &str,
) -> PyResult<()> {
    if h.tree().parent(child.node) == Some(h.node) {
        return Ok(());
    }
    Err(dom_err(&DOMException::NotFoundErr::TYPE_DEF, msg))
}

/// The nodes to insert for `new`: the children of a fragment, or
/// itself.
fn inserted(h: &DomNodeHandle, new: &DomNodeHandle) -> Vec<NodeId> {
    if h.is_fragment(new.node) {
        return h.tree().children(new.node).collect();
    }
    [new.node].into()
}

fn append(h: &DomNodeHandle, new: &DomNodeHandle) -> PyResult<()> {
    same_doc(h, new)?;
    for node in inserted(h, new) {
        h.tree_mut().append_child(h.node, node)?;
    }
    Ok(())
}

pub(super) fn append_child(
    h: &DomNodeHandle,
    [new]: &[ExiPyVal; 1],
) -> PyResult {
    append(h, node_arg(new, c"appendChild() expected a Node")?)?;
    Ok(*new)
}

pub(super) fn insert_before(
    h: &DomNodeHandle,
    [arg, next]: &[ExiPyVal; 2],
) -> PyResult {
    let new = node_arg(arg, c"expected Node for newChild")?;
    let Some(next) = next.given() else {
        append(h, new)?;
        return Ok(*arg);
    };
    let next = node_arg(next, c"expected Node or None for refChild")?;
    same_doc(h, new)?;
    same_doc(h, next)?;
    check_child(h, next, "refChild is not a child")?;
    for node in inserted(h, new) {
        h.tree_mut().insert_before(next.node, node)?;
    }
    Ok(*arg)
}

pub(super) fn remove_child(
    h: &DomNodeHandle,
    [arg]: &[ExiPyVal; 1],
) -> PyResult {
    let old = node_arg(arg, c"removeChild() expected a Node")?;
    same_doc(h, old)?;
    check_child(h, old, "oldChild is not a child")?;
    h.tree_mut().unlink(old.node);
    Ok(*arg)
}

pub(super) fn replace_child(
    h: &DomNodeHandle,
    [new, arg]: &[ExiPyVal; 2],
) -> PyResult {
    let new = node_arg(new, c"expected Node for newChild")?;
    let old = node_arg(arg, c"expected Node for oldChild")?;
    same_doc(h, new)?;
    same_doc(h, old)?;
    check_child(h, old, "oldChild is not a child")?;
    h.tree_mut().replace(old.node, new.node)?;
    Ok(*arg)
}

pub(super) fn clone_node(
    h: &DomNodeHandle,
    [deep]: &[ExiPyVal; 1],
) -> PyResult {
    let deep = deep.flag(c"deep must be a bool")?;
    let copy = h.tree_mut().copy(h.node, deep)?;
    Ok(h.wrap(copy))
}

/// Merged and empty Text nodes are unlinked, not freed: Python may
/// still hold them.
pub(super) fn normalize(doc: &mut ExiDocument<'static>, node: NodeId) {
    let kids: Vec<NodeId> = doc.children(node).collect();
    let mut before: Option<(NodeId, String)> = None;
    for k in kids {
        if doc.kind(k) != NodeKind::Text {
            before = None;
            if doc.kind(k) == NodeKind::Element {
                normalize(doc, k);
            }
            continue;
        }
        let text = doc.content(k);
        if text.is_empty() {
            doc.unlink(k);
        } else if let Some((first, all)) = &mut before {
            all.push_str(&text);
            let _ = doc.set_content(*first, all);
            doc.unlink(k);
        } else {
            before = Some((k, text));
        }
    }
}
