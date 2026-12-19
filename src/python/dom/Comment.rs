use core::ffi::CStr;

use super::{Node, Text};
use crate::python::ffi::{ExiPyPropDef, ExiPyTypeDef};

static DOC: &CStr = c"Comment()

Represents an XML comment node.

>>> import exi.dom
>>> doc = exi.dom.Document()
>>> c = doc.createComment(' note ')
>>> c.data
' note '
>>> c.toxml()
'<!-- note -->'
";

static PROPS: &[ExiPyPropDef] = props! {
    "data" => [Text::data, Text::set_data], c"Text content of the comment.";
    "length" => [Text::length], c"Number of characters in the comment.";
};

/// Type descriptor for `exi.dom.Comment`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!(
        refuse c"use Document.createComment() to create Comment nodes"
    ),
    props: PROPS.as_ptr(),
    ..Node::subtype(c"Comment", c"exi.dom.Comment", DOC)
};
