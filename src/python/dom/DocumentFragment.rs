use core::ffi::CStr;

use super::Node;
use crate::python::ffi::ExiPyTypeDef;

static DOC: &CStr = c"DocumentFragment()

Lightweight container for a fragment of a DOM tree.

>>> import exi.dom
>>> doc = exi.dom.parseString('<root/>')
>>> frag = doc.createDocumentFragment()
>>> _ = frag.appendChild(doc.createElement('a'))
>>> _ = frag.appendChild(doc.createElement('b'))
>>> _ = doc.documentElement.appendChild(frag)
>>> doc.toxml()
'<root><a/><b/></root>'
";

/// Type descriptor for `exi.dom.DocumentFragment`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!(
        refuse c"use Document.createDocumentFragment() to create DocumentFragment nodes"
    ),
    ..Node::subtype(c"DocumentFragment", c"exi.dom.DocumentFragment", DOC)
};
