use alloc::string::String;
use core::ffi::CStr;

use crate::dom::raw::RawDtd;

use super::Node;
use super::inner::DomNodeHandle;
use crate::python::ffi::{ExiPyPropDef, ExiPyTypeDef};

static DOC: &CStr = c"DocumentType()

Represents the DOCTYPE declaration of a Document.

>>> import exi.dom
>>> impl = exi.dom.getDOMImplementation()
>>> dt = impl.createDocumentType('html', '-//W3C//DTD HTML', 'http://example.com')
>>> dt.name
'html'
>>> dt.publicId
'-//W3C//DTD HTML'
";

/// The public and system identifiers, `None` when empty.
pub(super) fn external_ids(h: &DomNodeHandle) -> [Option<String>; 2] {
    // SAFETY: `h` is a live Doctype node, which is a `RawDtd`; its
    // strings end with a NUL.
    let dtd = unsafe { &*h.tree().raw(h.node).cast::<RawDtd>() };
    [dtd.ExternalID, dtd.SystemID].map(|id| {
        if id.is_null() {
            return None;
        }
        let id = unsafe { CStr::from_ptr(id.cast()) }.to_str().ok()?;
        (!id.is_empty()).then(|| id.into())
    })
}

fn public_id(h: &DomNodeHandle) -> Option<String> {
    let [public, _] = external_ids(h);
    public
}

fn system_id(h: &DomNodeHandle) -> Option<String> {
    let [_, system] = external_ids(h);
    system
}

static PROPS: &[ExiPyPropDef] = props! {
    "name" => [Node::own_name], c"Name of the DTD.";
    "publicId" => [public_id],
        c"Public identifier of the external subset, or None.";
    "systemId" => [system_id],
        c"System identifier of the external subset, or None.";
};

/// Type descriptor for `exi.dom.DocumentType`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!(
        refuse c"use DOMImplementation.createDocumentType() to create DocumentType nodes"
    ),
    props: PROPS.as_ptr(),
    ..Node::subtype(c"DocumentType", c"exi.dom.DocumentType", DOC)
};
