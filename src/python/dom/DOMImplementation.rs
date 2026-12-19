use core::ffi::CStr;

use crate::Doctype;

use crate::python::call::free;
use crate::python::ffi::{ExiPyMethodDef, ExiPyTypeDef};
use crate::python::value::{ExiPyVal, PyResult};

use super::DocumentType;
use super::inner::{DomDocInner, DomNodeHandle, make_exi_name};

static DOC: &CStr = c"DOMImplementation()

Provides methods for creating Document and DocumentType objects.

>>> import exi.dom
>>> impl = exi.dom.DOMImplementation()
>>> impl.hasFeature('XML', '1.0')
True
>>> doc = impl.createDocument(None, 'root', None)
>>> doc.toxml()
'<root/>'
";

static HAS_FEATURE_DOC: &CStr = c"hasFeature(feature, version)

Test whether the DOM implementation implements a specific feature.

>>> import exi.dom
>>> exi.dom.DOMImplementation().hasFeature('XML', '2.0')
True
";

static CREATE_DOC_DOC: &CStr =
    c"createDocument(namespaceURI, qualifiedName, doctype)

Create a new Document with an optional root element and DocumentType.

>>> import exi.dom
>>> impl = exi.dom.DOMImplementation()
>>> d = impl.createDocument('urn:x', 'x:root', None)
>>> d.documentElement.namespaceURI
'urn:x'
";

static CREATE_DT_DOC: &CStr =
    c"createDocumentType(qualifiedName, publicId, systemId)

Create an empty DocumentType node.

>>> import exi.dom
>>> impl = exi.dom.DOMImplementation()
>>> dt = impl.createDocumentType('note', None, 'note.dtd')
>>> dt.systemId
'note.dtd'
";

pub(super) fn implementation() -> ExiPyVal {
    ExiPyVal::object((), &TYPE_DEF)
}

fn has_feature((): (), [feature, _]: &[ExiPyVal; 2]) -> bool {
    let feature = feature.as_utf8().unwrap_or("");
    ["xml", "core"].iter().any(|f| feature.eq_ignore_ascii_case(f))
}

fn create_document((): (), [uri, qname, doctype]: &[ExiPyVal; 3]) -> PyResult {
    let h = DomDocInner::new_empty(c"failed to allocate Document")?;
    if let Some(doctype) = doctype.given() {
        let doctype = DomNodeHandle::arg(
            doctype,
            &DocumentType::TYPE_DEF,
            c"expected DocumentType or None",
        )?;
        let [public, system] = DocumentType::external_ids(doctype);
        h.tree_mut().set_doctype(Doctype {
            name: doctype.tree().node_name(doctype.node),
            public_id: &public.unwrap_or_default(),
            system_id: &system.unwrap_or_default(),
            text: "",
        });
    }
    if let Some(qname) = qname.as_utf8() {
        let mut doc = h.tree_mut();
        let root = doc.new_element(make_exi_name(uri.as_utf8(), qname))?;
        doc.set_root(root)?;
    }
    Ok(h.into_object())
}

fn create_document_type(
    (): (),
    [qname, public, system]: &[ExiPyVal; 3],
) -> PyResult {
    let name = qname.text(c"qualifiedName must be str")?;
    let mut h = DomDocInner::new_empty(c"failed to allocate DocumentType")?;
    let node = h.tree_mut().set_doctype(Doctype {
        name,
        public_id: public.as_utf8().unwrap_or(""),
        system_id: system.as_utf8().unwrap_or(""),
        text: "",
    });
    h.node = node;
    Ok(h.into_object())
}

static METHODS: &[ExiPyMethodDef] = methods! {
    "hasFeature"(2) => has_feature, HAS_FEATURE_DOC;
    "createDocument"(3) => create_document, CREATE_DOC_DOC;
    "createDocumentType"(3) => create_document_type, CREATE_DT_DOC;
};

/// Type descriptor for `exi.dom.DOMImplementation`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!("DOMImplementation"(0) => |_| implementation()),
    free_fn: Some(free::<()>),
    methods: METHODS.as_ptr(),
    ..ExiPyTypeDef::new(
        c"DOMImplementation",
        c"exi.dom.DOMImplementation",
        DOC,
    )
};
