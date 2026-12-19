//! The attributes of an element. The state is the handle of the
//! element, so methods that `Element` also has are its functions.

use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::CStr;

use crate::dom::NodeId;

use crate::python::call::free;
use crate::python::ffi::{ExiPyMethodDef, ExiPyPropDef, ExiPyTypeDef};
use crate::python::sax::host::{call_method, dict};
use crate::python::value::{ExiPyErr, ExiPyVal, PyError, PyResult};

use super::DOMException;
use super::Element::{
    get_attribute_node, get_attribute_node_ns, named, named_ns,
    set_attribute_node,
};
use super::NodeList::position;
use super::inner::{DomDocInner, DomNodeHandle, dom_err, qname_of};

static DOC: &CStr = cr#"NamedNodeMap()

Collection of Attr nodes on an Element, accessible by name or index.

>>> import exi.dom
>>> doc = exi.dom.parseString('<item id="1" mode="fast"/>')
>>> attrs = doc.documentElement.attributes
>>> len(attrs)
2
>>> attrs['id'].value
'1'
>>> 'mode' in attrs
True
"#;

static LENGTH_DOC: &CStr = cr#"Number of attributes in the map.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a x="1"/>')
>>> doc.documentElement.attributes.length
1
"#;

static ITEM_DOC: &CStr = cr#"item(index)

Return the Attr node at 'index', or None if out of range.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a x="1"/>')
>>> doc.documentElement.attributes.item(0).name
'x'
"#;

static GET_NAMED_DOC: &CStr = cr#"getNamedItem(name)

Return the Attr node with qualified name 'name', or None.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a x="1"/>')
>>> doc.documentElement.attributes.getNamedItem('x').value
'1'
"#;

static SET_NAMED_DOC: &CStr = c"setNamedItem(node)

Add or replace an Attr node on the element.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a/>')
>>> attr = doc.createAttribute('x')
>>> attr.value = '1'
>>> _ = doc.documentElement.attributes.setNamedItem(attr)
>>> doc.documentElement.getAttribute('x')
'1'
";

static REMOVE_NAMED_DOC: &CStr = cr#"removeNamedItem(name)

Remove and return the Attr node named 'name'.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a x="1"/>')
>>> removed = doc.documentElement.attributes.removeNamedItem('x')
>>> removed.value
'1'
"#;

static GET_NAMED_NS_DOC: &CStr = cr#"getNamedItemNS(namespaceURI, localName)

Return the Attr node with (namespaceURI, localName), or None.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a xmlns:p="urn:x" p:k="v"/>')
>>> doc.documentElement.attributes.getNamedItemNS('urn:x', 'k').value
'v'
"#;

static REMOVE_NAMED_NS_DOC: &CStr =
    cr#"removeNamedItemNS(namespaceURI, localName)

Remove and return the Attr node with (namespaceURI, localName).

>>> import exi.dom
>>> doc = exi.dom.parseString('<a xmlns:p="urn:x" p:k="v"/>')
>>> doc.documentElement.attributes.removeNamedItemNS('urn:x', 'k').value
'v'
"#;

static KEYS_DOC: &CStr = cr#"keys()

Return a view of attribute names.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a x="1"/>')
>>> list(doc.documentElement.attributes.keys())
['x']
"#;

static ITEMS_DOC: &CStr = cr#"items()

Return a view of (name, value) pairs.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a x="1"/>')
>>> list(doc.documentElement.attributes.items())
[('x', '1')]
"#;

static VALUES_DOC: &CStr = cr#"values()

Return a view of attribute values.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a x="1"/>')
>>> list(doc.documentElement.attributes.values())
['1']
"#;

/// The `attributes` of the element `h`.
pub fn make_named_node_map(h: &DomNodeHandle) -> ExiPyVal {
    let handle = DomNodeHandle { doc: h.doc.clone(), node: h.node };
    ExiPyVal::object(handle, &TYPE_DEF)
}

fn new(_: &[ExiPyVal; 0]) -> PyResult {
    let mut h = DomDocInner::new_empty(c"failed to allocate NamedNodeMap")?;
    let empty = h.tree_mut().new_element("empty")?;
    h.node = empty;
    Ok(ExiPyVal::object(h, &TYPE_DEF))
}

fn length(h: &DomNodeHandle) -> isize {
    h.tree().attributes(h.node).count() as isize
}

fn contains(h: &DomNodeHandle, key: &ExiPyVal) -> bool {
    named(h, &[*key]).is_ok_and(|attr| attr.is_some())
}

fn get_item(h: &DomNodeHandle, key: &ExiPyVal) -> PyResult {
    if let Ok(index) = key.integer(c"") {
        let attrs: Vec<NodeId> = h.tree().attributes(h.node).collect();
        let Some(i) = position(index, attrs.len()) else {
            let msg = c"NamedNodeMap index out of range";
            return Err(PyError::new(ExiPyErr::IndexError, msg));
        };
        return Ok(h.wrap(attrs[i]));
    }
    key.text(c"key must be str or int")?;
    get_attribute_node(h, &[*key])?
        .ok_or(PyError::new(ExiPyErr::KeyError, c"attribute not found"))
}

fn item(
    h: &DomNodeHandle,
    [index]: &[ExiPyVal; 1],
) -> PyResult<Option<ExiPyVal>> {
    let index = index.integer(c"item() index must be int")?;
    let nth = |i| h.tree().attributes(h.node).nth(i);
    Ok(usize::try_from(index).ok().and_then(nth).map(|a| h.wrap(a)))
}

/// The attribute to remove, or `NotFoundErr`.
fn found(attr: Option<NodeId>) -> PyResult<NodeId> {
    attr.ok_or_else(|| {
        let missing = &DOMException::NotFoundErr::TYPE_DEF;
        dom_err(missing, "attribute not found")
    })
}

/// Unlinks the attribute and returns a detached copy of it.
fn remove_named_item(h: &DomNodeHandle, args: &[ExiPyVal; 1]) -> PyResult {
    let attr = found(named(h, args)?)?;
    let copy = {
        let mut doc = h.tree_mut();
        let value = doc.content(attr);
        let qname = qname_of(&doc, attr);
        let uri = doc.name(attr).map_or("".into(), |n| String::from(n.uri()));
        let local = String::from(doc.node_name(attr));
        doc.unlink(attr);
        if uri.is_empty() {
            doc.new_attribute(qname.as_str(), &value)?
        } else {
            doc.new_attribute((uri.as_str(), local.as_str()), &value)?
        }
    };
    Ok(h.wrap(copy))
}

fn remove_named_item_ns(h: &DomNodeHandle, args: &[ExiPyVal; 2]) -> PyResult {
    let attr = found(named_ns(h, args)?)?;
    h.tree_mut().unlink(attr);
    Ok(h.wrap(attr))
}

/// Calls `method` of a `dict` of the attributes.
fn view(h: &DomNodeHandle, method: &'static CStr) -> PyResult {
    // Collected first: Python code may run while the dict is made.
    let items: Vec<(String, String)> = {
        let doc = h.tree();
        let attrs = doc.attributes(h.node);
        attrs.map(|a| (qname_of(&doc, a), doc.content(a))).collect()
    };
    call_method(&dict(items)?, method, &[])
}

static METHODS: &[ExiPyMethodDef] = methods! {
    "item"(1) => item, ITEM_DOC;
    "getNamedItem"(1) => get_attribute_node, GET_NAMED_DOC;
    "setNamedItem"(1) => set_attribute_node, SET_NAMED_DOC;
    "removeNamedItem"(1) => remove_named_item, REMOVE_NAMED_DOC;
    "getNamedItemNS"(2) => get_attribute_node_ns, GET_NAMED_NS_DOC;
    "setNamedItemNS"(1) => set_attribute_node, SET_NAMED_DOC;
    "removeNamedItemNS"(2) => remove_named_item_ns, REMOVE_NAMED_NS_DOC;
    "keys"(0) => |h, _| view(h, c"keys"), KEYS_DOC;
    "items"(0) => |h, _| view(h, c"items"), ITEMS_DOC;
    "values"(0) => |h, _| view(h, c"values"), VALUES_DOC;
};

static PROPS: &[ExiPyPropDef] = props! {
    "length" => [length], LENGTH_DOC;
};

/// Type descriptor for `exi.dom.NamedNodeMap`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!("NamedNodeMap"(0) => new),
    free_fn: Some(free::<DomNodeHandle>),
    len_fn: length!(length),
    contains_fn: lookup!(contains),
    getitem_fn: lookup!(get_item),
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    ..ExiPyTypeDef::new(c"NamedNodeMap", c"exi.dom.NamedNodeMap", DOC)
};
