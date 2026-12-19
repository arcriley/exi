use core::ffi::CStr;

use crate::python::ffi::{ExiPyPropDef, ExiPyTypeDef};
use crate::python::value::{ExiPyVal, PyResult};

use super::inner::DomNodeHandle;
use super::{Node, Text};

static DOC: &CStr = cr#"ProcessingInstruction()

Represents an XML processing instruction (PI).

>>> import exi.dom
>>> doc = exi.dom.Document()
>>> pi = doc.createProcessingInstruction('xml-stylesheet', 'href="a.css"')
>>> pi.target
'xml-stylesheet'
>>> pi.data
'href="a.css"'
"#;

fn set_target(h: &DomNodeHandle, target: &ExiPyVal) -> PyResult<()> {
    h.tree_mut().rename(h.node, target.text(c"target must be str")?)?;
    Ok(())
}

static PROPS: &[ExiPyPropDef] = props! {
    "target" => [Node::own_name, set_target],
        c"Target of the processing instruction.";
    "data" => [Text::data, Text::set_data],
        c"Data of the processing instruction.";
};

/// Type descriptor for `exi.dom.ProcessingInstruction`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!(
        refuse c"use Document.createProcessingInstruction() to create ProcessingInstruction nodes"
    ),
    props: PROPS.as_ptr(),
    ..Node::subtype(
        c"ProcessingInstruction",
        c"exi.dom.ProcessingInstruction",
        DOC,
    )
};
