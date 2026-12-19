//! The document behind the Python nodes, and the handle each holds.

use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Ref, RefCell, RefMut};
use core::ffi::CStr;
use core::mem::ManuallyDrop;

use crate::dom::{Document as ExiDocument, NodeId, NodeKind};
use crate::strings::{GlobalConfig, GlobalStrings};
use crate::{ErrorKind, Name};

use crate::python::ffi::ExiPyTypeDef;
use crate::python::sax::host::{HostRef, new_exception, raise_obj};
use crate::python::value::{ExiPyErr, ExiPyVal, PyError, PyResult};

use super::{
    Attr, Comment, DOMException, Document, DocumentFragment, DocumentType,
    Element, Node, ProcessingInstruction, Text,
};

/// A document and the string pool it borrows.
pub struct DomDocInner {
    strings: *mut GlobalStrings,
    doc: ManuallyDrop<ExiDocument<'static>>,
    fragments: Vec<NodeId>,
}

impl DomDocInner {
    /// Makes a string pool and the document that `build` returns. The
    /// handle is on the document node.
    pub fn build(
        build: impl FnOnce(
            &'static GlobalStrings,
        ) -> crate::Result<ExiDocument<'static>>,
    ) -> crate::Result<DomNodeHandle> {
        let strings = GlobalStrings::new(GlobalConfig::new())?;
        let strings = Box::into_raw(Box::new(strings));
        // `doc` drops before `strings`, here and in `drop`.
        match build(unsafe { &*strings }) {
            Ok(doc) => {
                let node = doc.document_node();
                let doc = ManuallyDrop::new(doc);
                let inner = Self { strings, doc, fragments: Vec::new() };
                Ok(DomNodeHandle { doc: Rc::new(RefCell::new(inner)), node })
            }
            Err(e) => {
                drop(unsafe { Box::from_raw(strings) });
                Err(e)
            }
        }
    }

    /// An empty document, or `MemoryError(msg)`.
    pub fn new_empty(msg: &'static CStr) -> PyResult<DomNodeHandle> {
        Self::build(|strings| Ok(ExiDocument::new(strings)))
            .map_err(|_| PyError::new(ExiPyErr::MemoryError, msg))
    }

    pub fn mark_fragment(&mut self, id: NodeId) {
        if !self.fragments.contains(&id) {
            self.fragments.push(id);
        }
    }
}

impl Drop for DomDocInner {
    fn drop(&mut self) {
        unsafe {
            ManuallyDrop::drop(&mut self.doc);
            drop(Box::from_raw(self.strings));
        }
    }
}

/// What a node object, or the `NamedNodeMap` of an element, holds.
pub struct DomNodeHandle {
    pub doc: Rc<RefCell<DomDocInner>>,
    pub node: NodeId,
}

impl DomNodeHandle {
    pub fn tree(&self) -> Ref<'_, ExiDocument<'static>> {
        Ref::map(self.doc.borrow(), |inner| &*inner.doc)
    }

    pub fn tree_mut(&self) -> RefMut<'_, ExiDocument<'static>> {
        RefMut::map(self.doc.borrow_mut(), |inner| &mut *inner.doc)
    }

    /// The Python object for the node, of the type its kind has.
    pub fn into_object(self) -> ExiPyVal {
        let type_def = match self.kind() {
            _ if self.is_fragment(self.node) => &DocumentFragment::TYPE_DEF,
            NodeKind::Document => &Document::TYPE_DEF,
            NodeKind::Element => &Element::TYPE_DEF,
            NodeKind::Attribute => &Attr::TYPE_DEF,
            NodeKind::Text => &Text::TYPE_DEF,
            NodeKind::Comment => &Comment::TYPE_DEF,
            NodeKind::ProcessingInstruction => {
                &ProcessingInstruction::TYPE_DEF
            }
            NodeKind::Doctype => &DocumentType::TYPE_DEF,
            NodeKind::EntityReference => &Node::TYPE_DEF,
        };
        ExiPyVal::object(self, type_def)
    }

    /// Another node of the same document.
    pub fn wrap(&self, node: NodeId) -> ExiPyVal {
        Self { doc: self.doc.clone(), node }.into_object()
    }

    pub fn is_fragment(&self, node: NodeId) -> bool {
        self.doc.borrow().fragments.contains(&node)
    }

    pub fn kind(&self) -> NodeKind {
        self.tree().kind(self.node)
    }

    /// Reads an argument of type `type_def`, or returns
    /// `TypeError(msg)`.
    pub fn arg<'a>(
        arg: &'a ExiPyVal,
        type_def: &'static ExiPyTypeDef,
        msg: &'static CStr,
    ) -> PyResult<&'a Self> {
        if !arg.has_handle(type_def) {
            return Err(PyError::type_error(msg));
        }
        Ok(unsafe { &*arg.ptr.cast() })
    }

    /// Refuses a node of another document.
    pub fn check_same_doc(&self, other: &Self, msg: &str) -> PyResult<()> {
        if Rc::ptr_eq(&self.doc, &other.doc) {
            return Ok(());
        }
        Err(dom_err(&DOMException::WrongDocumentErr::TYPE_DEF, msg))
    }
}

/// `type_def(msg)` as the exception a call ends with.
pub fn dom_err(type_def: &'static ExiPyTypeDef, msg: &str) -> PyError {
    match new_exception(type_def, &[msg.into()]) {
        Ok(val) => match HostRef::from_val(&val) {
            Some(exc) => raise_obj(exc.as_ptr()),
            None => PyError::runtime(c"DOM error"),
        },
        Err(e) => e,
    }
}

/// `?` on a libexi result raises the `DOMException` nearest to its
/// [`ErrorKind`].
impl From<crate::Error> for PyError {
    fn from(e: crate::Error) -> Self {
        let type_def = match e.kind() {
            ErrorKind::Xml => &DOMException::SyntaxErr::TYPE_DEF,
            ErrorKind::Schema | ErrorKind::Unencodable => {
                &DOMException::ValidationErr::TYPE_DEF
            }
            ErrorKind::Arg => &DOMException::InvalidCharacterErr::TYPE_DEF,
            ErrorKind::State => &DOMException::HierarchyRequestErr::TYPE_DEF,
            _ => &DOMException::TYPE_DEF,
        };
        dom_err(type_def, &format!("{e}"))
    }
}

/// `prefix:local`, or `local` without a prefix.
pub fn qualified(name: &Name<'_>) -> String {
    match name.prefix() {
        Some(p) if !p.is_empty() => format!("{p}:{}", name.local_name()),
        _ => name.local_name().into(),
    }
}

pub fn qname_of(doc: &ExiDocument<'static>, id: NodeId) -> String {
    match doc.name(id) {
        Some(name) => qualified(&name),
        None => doc.node_name(id).into(),
    }
}

/// The name a Python caller gave as a URI and a qualified name.
pub fn make_exi_name<'a>(uri: Option<&'a str>, qname: &'a str) -> Name<'a> {
    let (prefix, local) = match qname.split_once(':') {
        Some((prefix, local)) => (prefix, local),
        None => ("", qname),
    };
    let name = match uri {
        Some(u) if !u.is_empty() => Name::new(u, local),
        _ => Name::local(local),
    };
    if prefix.is_empty() { name } else { name.with_prefix(prefix) }
}
