use alloc::rc::Rc;
use alloc::vec::Vec;
use core::ffi::CStr;

use crate::dom::{Document as ExiDocument, NodeId, NodeKind};
use crate::grammar::GrammarSet;
use crate::{Coding, Options, Writer, WriterConfig};

use crate::python::ffi::{ExiPyMethodDef, ExiPyPropDef, ExiPyTypeDef};
use crate::python::value::{ExiPyErr, ExiPyVal, PyError, PyResult};

use super::Element::{get_elements_by_tag_name, get_elements_by_tag_name_ns};
use super::inner::{DomDocInner, DomNodeHandle, make_exi_name};
use super::{DOMImplementation, Node};

static DOC: &CStr = c"Document()

Represents an entire XML or EXI document.

>>> import exi.dom
>>> doc = exi.dom.Document()
>>> root = doc.createElement('catalog')
>>> _ = doc.appendChild(root)
>>> _ = root.appendChild(doc.createElement('book'))
>>> doc.toxml()
'<catalog><book/></catalog>'
";

static CREATE_ELEM_DOC: &CStr = c"createElement(tagName)

Create an Element node with the given tag name.

>>> import exi.dom
>>> doc = exi.dom.Document()
>>> doc.createElement('item').tagName
'item'
";

static CREATE_ELEM_NS_DOC: &CStr =
    c"createElementNS(namespaceURI, qualifiedName)

Create an Element node with a namespace URI and qualified name.

>>> import exi.dom
>>> doc = exi.dom.Document()
>>> el = doc.createElementNS('urn:x', 'x:item')
>>> (el.namespaceURI, el.localName)
('urn:x', 'item')
";

static CREATE_TEXT_DOC: &CStr = c"createTextNode(data)

Create a Text node with the given string data.

>>> import exi.dom
>>> doc = exi.dom.Document()
>>> doc.createTextNode('hello').data
'hello'
";

static CREATE_COMMENT_DOC: &CStr = c"createComment(data)

Create a Comment node.

>>> import exi.dom
>>> doc = exi.dom.Document()
>>> doc.createComment(' note ').data
' note '
";

static CREATE_PI_DOC: &CStr = c"createProcessingInstruction(target, data)

Create a ProcessingInstruction node.

>>> import exi.dom
>>> doc = exi.dom.Document()
>>> doc.createProcessingInstruction('pi', 'x').target
'pi'
";

static CREATE_ATTR_DOC: &CStr = c"createAttribute(name)

Create a detached Attr node.

>>> import exi.dom
>>> doc = exi.dom.Document()
>>> doc.createAttribute('id').name
'id'
";

static CREATE_ATTR_NS_DOC: &CStr =
    c"createAttributeNS(namespaceURI, qualifiedName)

Create a detached namespace-qualified Attr node.

>>> import exi.dom
>>> doc = exi.dom.Document()
>>> a = doc.createAttributeNS('urn:x', 'x:id')
>>> (a.namespaceURI, a.localName)
('urn:x', 'id')
";

static CREATE_FRAG_DOC: &CStr = c"createDocumentFragment()

Create an empty DocumentFragment node.

>>> import exi.dom
>>> doc = exi.dom.Document()
>>> doc.createDocumentFragment().nodeType == exi.dom.DOCUMENT_FRAGMENT_NODE
True
";

static IMPORT_NODE_DOC: &CStr = c"importNode(node, deep=False)

Import a node from another document into this document.

>>> import exi.dom
>>> d1 = exi.dom.parseString('<a><b>hi</b></a>')
>>> d2 = exi.dom.Document()
>>> imp = d2.importNode(d1.documentElement, True)
>>> imp.toxml()
'<a><b>hi</b></a>'
";

static GET_ELEMS_DOC: &CStr = c"getElementsByTagName(name)

Return a NodeList of all elements in the document with tag name 'name'.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a><b/><b/></a>')
>>> len(doc.getElementsByTagName('b'))
2
";

static GET_ELEMS_NS_DOC: &CStr =
    cr#"getElementsByTagNameNS(namespaceURI, localName)

Return a NodeList of all elements matching (namespaceURI, localName).

>>> import exi.dom
>>> doc = exi.dom.parseString('<a xmlns="urn:x"><b/></a>')
>>> len(doc.getElementsByTagNameNS('urn:x', 'b'))
1
"#;

static GET_BY_ID_DOC: &CStr = cr#"getElementById(elementId)

Return the first element with an 'id' or 'xml:id' attribute matching elementId, or None.

>>> import exi.dom
>>> doc = exi.dom.parseString('<a><b id="target"/></a>')
>>> doc.getElementById('target').tagName
'b'
"#;

static TOEXI_DOC: &CStr =
    c"toexi(schema=None, strict=False, coding='bit-packed')

Serialize this Document to EXI bytes (optionally schema-informed).

>>> import exi.dom
>>> doc = exi.dom.parseString('<root><x>1</x></root>')
>>> exi_bytes = doc.toexi()
>>> exi.dom.parseString(exi_bytes).toxml()
'<root><x>1</x></root>'
";

const DATA: &CStr = c"data must be str";

fn new(_: &[ExiPyVal; 0]) -> PyResult {
    let h = DomDocInner::new_empty(c"failed to allocate Document")?;
    Ok(h.into_object())
}

/// Reads `(namespaceURI, qualifiedName)` arguments.
fn name_args([uri, qname]: &[ExiPyVal; 2]) -> PyResult<crate::Name<'_>> {
    let uri = uri.opt_text(c"uri must be str or None")?;
    Ok(make_exi_name(uri, qname.text(c"qualifiedName must be str")?))
}

/// Adds a node with `make` and returns its Python object.
fn create(
    h: &DomNodeHandle,
    make: impl FnOnce(&mut ExiDocument<'static>) -> crate::Result<NodeId>,
) -> PyResult {
    let id = make(&mut h.tree_mut())?;
    Ok(h.wrap(id))
}

fn create_element(h: &DomNodeHandle, [tag]: &[ExiPyVal; 1]) -> PyResult {
    let tag = tag.text(c"tagName must be str")?;
    create(h, |doc| doc.new_element(tag))
}

fn create_element_ns(h: &DomNodeHandle, args: &[ExiPyVal; 2]) -> PyResult {
    let name = name_args(args)?;
    create(h, |doc| doc.new_element(name))
}

fn create_text_node(h: &DomNodeHandle, [data]: &[ExiPyVal; 1]) -> PyResult {
    let data = data.text(DATA)?;
    create(h, |doc| Ok(doc.new_text(data)))
}

fn create_comment(h: &DomNodeHandle, [data]: &[ExiPyVal; 1]) -> PyResult {
    let data = data.text(DATA)?;
    create(h, |doc| Ok(doc.new_comment(data)))
}

fn create_pi(h: &DomNodeHandle, [target, data]: &[ExiPyVal; 2]) -> PyResult {
    let (target, data) =
        (target.text(c"target must be str")?, data.text(DATA)?);
    create(h, |doc| Ok(doc.new_pi(target, data)))
}

fn create_attribute(h: &DomNodeHandle, [name]: &[ExiPyVal; 1]) -> PyResult {
    let name = name.text(c"name must be str")?;
    create(h, |doc| doc.new_attribute(name, ""))
}

fn create_attribute_ns(h: &DomNodeHandle, args: &[ExiPyVal; 2]) -> PyResult {
    let name = name_args(args)?;
    create(h, |doc| doc.new_attribute(name, ""))
}

/// A fragment is an element that the document has marked as one.
fn create_fragment(h: &DomNodeHandle, _: &[ExiPyVal; 0]) -> PyResult {
    let id = h.tree_mut().new_element("__fragment")?;
    h.doc.borrow_mut().mark_fragment(id);
    Ok(h.wrap(id))
}

fn import_node(h: &DomNodeHandle, [node, deep]: &[ExiPyVal; 2]) -> PyResult {
    let Some(node) = node.set() else {
        return Err(PyError::type_error(
            c"importNode() missing required argument: 'node'",
        ));
    };
    let node = Node::node_arg(node, c"expected Node")?;
    let deep = deep.flag(c"deep must be bool")?;
    create(h, |doc| {
        if Rc::ptr_eq(&h.doc, &node.doc) {
            return doc.copy(node.node, deep);
        }
        doc.import(&node.tree(), node.node, deep)
    })
}

const XML_ID: (&str, &str) = ("http://www.w3.org/XML/1998/namespace", "id");

/// The first element below `node` whose `id` or `xml:id` is `id`.
fn find_id(
    doc: &ExiDocument<'static>,
    node: NodeId,
    id: &str,
) -> Option<NodeId> {
    doc.children(node).filter(|&k| doc.kind(k) == NodeKind::Element).find_map(
        |k| {
            if doc.attribute(k, "id").as_deref() == Some(id)
                || doc.attribute(k, XML_ID).as_deref() == Some(id)
            {
                return Some(k);
            }
            find_id(doc, k, id)
        },
    )
}

fn get_element_by_id(
    h: &DomNodeHandle,
    [id]: &[ExiPyVal; 1],
) -> PyResult<Option<ExiPyVal>> {
    let id = id.text(c"elementId must be str")?;
    let found = find_id(&h.tree(), h.node, id);
    Ok(found.map(|n| h.wrap(n)))
}

/// Reads a schema argument: `.exig`, or XSD text when it starts with
/// `<`.
pub(super) fn load_grammar_set(
    schema: Option<&[u8]>,
) -> crate::Result<GrammarSet> {
    match schema {
        None => Ok(GrammarSet::schemaless()),
        Some(xsd) if xsd.trim_ascii_start().starts_with(b"<") => {
            GrammarSet::from_xsd(xsd)
        }
        Some(exig) => GrammarSet::from_exig(exig),
    }
}

fn toexi(
    h: &DomNodeHandle,
    [schema, strict, coding]: &[ExiPyVal; 3],
) -> PyResult {
    let schema = schema.given().and_then(ExiPyVal::as_bytes);
    let strict = strict.flag(c"strict must be bool")?;
    let coding = match coding.as_utf8().unwrap_or("bit-packed") {
        "bit-packed" | "bit_packed" => Coding::BitPacked,
        "byte-aligned" | "byte_aligned" => Coding::ByteAligned,
        _ => {
            return Err(PyError::new(
                ExiPyErr::ValueError,
                c"coding must be 'bit-packed' or 'byte-aligned'",
            ));
        }
    };
    let set = load_grammar_set(schema)?;
    let doc = h.tree();
    let grammars = set.attach(doc.strings())?;
    let options = Options::builder().coding(coding).strict(strict).build()?;
    let config = WriterConfig::new(options, &grammars);
    let mut w = Writer::new(Vec::new(), config)?;
    doc.write(&mut w)?;
    Ok(ExiPyVal::bytes(w.into_sink()))
}

fn doctype(h: &DomNodeHandle) -> Option<ExiPyVal> {
    Node::linked(h, |d, n| {
        d.children(n).find(|&k| d.kind(k) == NodeKind::Doctype)
    })
}

static METHODS: &[ExiPyMethodDef] = methods! {
    "createElement"(1) => create_element, CREATE_ELEM_DOC;
    "createElementNS"(2) => create_element_ns, CREATE_ELEM_NS_DOC;
    "createTextNode"(1) => create_text_node, CREATE_TEXT_DOC;
    "createComment"(1) => create_comment, CREATE_COMMENT_DOC;
    "createProcessingInstruction"(2) => create_pi, CREATE_PI_DOC;
    "createAttribute"(1) => create_attribute, CREATE_ATTR_DOC;
    "createAttributeNS"(2) => create_attribute_ns, CREATE_ATTR_NS_DOC;
    "createDocumentFragment"(0) => create_fragment, CREATE_FRAG_DOC;
    "importNode"["node", "deep"] => import_node, IMPORT_NODE_DOC;
    "getElementsByTagName"(1) => get_elements_by_tag_name, GET_ELEMS_DOC;
    "getElementsByTagNameNS"(2) => get_elements_by_tag_name_ns, GET_ELEMS_NS_DOC;
    "getElementById"(1) => get_element_by_id, GET_BY_ID_DOC;
    "toexi"["schema", "strict", "coding"] => toexi, TOEXI_DOC;
};

static PROPS: &[ExiPyPropDef] = props! {
    "documentElement" => [|h| Node::linked(h, |d, _| d.root())],
        c"The root Element of the document, or None.";
    "doctype" => [doctype], c"The DocumentType node, or None.";
    "implementation" => [|()| DOMImplementation::implementation()],
        c"The DOMImplementation object for this document.";
};

/// Type descriptor for `exi.dom.Document`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!("Document"(0) => new),
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    ..Node::subtype(c"Document", c"exi.dom.Document", DOC)
};
