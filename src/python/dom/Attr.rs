use core::ffi::CStr;

use crate::dom::NodeKind;

use crate::python::ffi::{ExiPyPropDef, ExiPyTypeDef};
use crate::python::value::ExiPyVal;

use super::inner::{DomNodeHandle, qname_of};
use super::{Node, Text};

static DOC: &CStr = cr#"Attr()

Represents an attribute of an Element.

>>> import exi.dom
>>> doc = exi.dom.parseString('<item id="42"/>')
>>> attr = doc.documentElement.getAttributeNode('id')
>>> attr.name
'id'
>>> attr.value
'42'
>>> attr.ownerElement.tagName
'item'
"#;

fn owner_element(h: &DomNodeHandle) -> Option<ExiPyVal> {
    let parent = h.tree().parent(h.node)?;
    (h.tree().kind(parent) == NodeKind::Element).then(|| h.wrap(parent))
}

static PROPS: &[ExiPyPropDef] = props! {
    "name" => [
        |h: &DomNodeHandle| qname_of(&h.tree(), h.node)
    ], c"Qualified name of the attribute.";
    "value" => [
        Text::data, |h, v| Node::set_content(h, v, c"Attr.value must be str")
    ], c"String value of the attribute.";
    "specified" => [|()| true],
        c"True if this attribute was explicitly given a value.";
    "ownerElement" => [owner_element],
        c"The Element node this attribute is attached to, or None.";
};

/// Type descriptor for `exi.dom.Attr`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!(
        refuse c"use Document.createAttribute() to create Attr nodes"
    ),
    props: PROPS.as_ptr(),
    ..Node::subtype(c"Attr", c"exi.dom.Attr", DOC)
};
