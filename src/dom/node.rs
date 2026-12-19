// src/dom/node.rs
//
// Nodes and their ids
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Ids and kinds of nodes, and the pointers behind the ids.

use super::*;

/// A node of a [`Document`]: a slot number and a generation, so an id
/// kept after its node is freed is recognized instead of reaching
/// another node.
///
/// ```
/// use exi::dom::Document;
/// # use exi::strings::{GlobalConfig, GlobalStrings};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// let mut doc = Document::new(&strings);
/// let old = doc.new_text("a");
/// doc.remove(old);
/// let new = doc.new_text("b");
/// assert!(!doc.contains(old) && doc.contains(new));
/// assert_ne!(old, new);
/// # Ok::<(), exi::Error>(())
/// ```
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId {
    pub(super) index: u32,
    pub(super) generation: u32,
}

/// What a node is. The C `type` field holds libxml2's numbers for these
/// ([`raw`]).
///
/// ```
/// use exi::dom::{Document, NodeKind};
/// # use exi::strings::{GlobalConfig, GlobalStrings};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// let mut doc = Document::new(&strings);
/// let note = doc.new_comment("note");
/// assert_eq!(doc.kind(note), NodeKind::Comment);
/// assert_eq!(doc.kind(doc.document_node()), NodeKind::Document);
/// # Ok::<(), exi::Error>(())
/// ```
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum NodeKind {
    Document,
    Element,
    Attribute,
    Text,
    Comment,
    ProcessingInstruction,
    EntityReference,
    Doctype,
}

impl NodeKind {
    pub(super) fn of(t: core::ffi::c_int) -> NodeKind {
        match t {
            EXI_DOCUMENT_NODE => NodeKind::Document,
            EXI_ELEMENT_NODE => NodeKind::Element,
            EXI_ATTRIBUTE_NODE => NodeKind::Attribute,
            EXI_TEXT_NODE | EXI_CDATA_SECTION_NODE => NodeKind::Text,
            EXI_COMMENT_NODE => NodeKind::Comment,
            EXI_PI_NODE => NodeKind::ProcessingInstruction,
            EXI_ENTITY_REF_NODE => NodeKind::EntityReference,
            _ => NodeKind::Doctype,
        }
    }
}

/// Children or attributes, in order.
///
/// ```
/// use exi::dom::Document;
/// # use exi::strings::{GlobalConfig, GlobalStrings};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// let mut doc = Document::new(&strings);
/// let list = doc.new_element("list")?;
/// let items = [doc.new_child(list, "a", None)?, doc.new_child(list, "b", None)?];
/// assert!(doc.children(list).eq(items));
/// # Ok::<(), exi::Error>(())
/// ```
pub struct Children<'d, 'g> {
    pub(super) doc: &'d Document<'g>,
    pub(super) next: Option<NodeId>,
}

impl Iterator for Children<'_, '_> {
    type Item = NodeId;
    fn next(&mut self) -> Option<NodeId> {
        let n = self.next?;
        self.next = self.doc.next_sibling(n);
        Some(n)
    }
}

impl<'g> Document<'g> {
    pub(super) fn live_ptr(&self, n: NodeId) -> Option<*mut RawCommon> {
        let d = self.d();
        let idx = n.index as usize;
        let ptr = *d.ptrs.get(idx)?;
        (d.gens[idx] == n.generation && !ptr.is_null()).then_some(ptr)
    }

    pub(super) fn p(&self, n: NodeId) -> *mut RawCommon {
        self.live_ptr(n).unwrap_or_else(|| {
            panic!("NodeId {n:?} is not a live node of this document")
        })
    }

    /// The slot of a live node: 0 for the document itself.
    ///
    /// # Safety
    ///
    /// `p` is a live node.
    unsafe fn slot_of(&self, p: *mut RawCommon) -> u32 {
        if p == self.doc_ptr() as *mut RawCommon {
            0
        } else {
            // SAFETY: the caller's contract.
            unsafe { node_slot(p) }
        }
    }

    /// The id of a node of this document, from its pointer.
    pub(crate) fn id(&self, p: *mut RawCommon) -> NodeId {
        // SAFETY: `p` is a node of this document.
        let index = unsafe { self.slot_of(p) };
        NodeId { index, generation: self.d().gens[index as usize] }
    }

    pub(super) fn opt(&self, p: *mut RawNode) -> Option<NodeId> {
        (!p.is_null()).then(|| self.id(p as *mut RawCommon))
    }

    /// Whether `n` is a live node of this document.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let text = doc.new_text("hello");
    /// assert!(doc.contains(text));
    /// doc.remove(text);
    /// assert!(!doc.contains(text));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn contains(&self, n: NodeId) -> bool {
        self.live_ptr(n).is_some()
    }

    /// The id for a node pointer from C. `None` if `p` is not a live
    /// node of this document.
    ///
    /// ```
    /// # use exi::{dom::{Document, raw::RawCommon}, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let text = doc.new_text("reading");
    /// let raw = doc.raw(text);
    /// assert_eq!(doc.node_id(raw), Some(text));
    /// doc.remove(text);
    /// assert!(!doc.contains(text));
    /// assert_eq!(doc.node_id(raw), None);
    /// assert_eq!(doc.node_id(core::ptr::dangling::<RawCommon>()), None);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn node_id(&self, p: *const RawCommon) -> Option<NodeId> {
        let d = self.d();
        d.ptrs
            .iter()
            .enumerate()
            .find(|&(_, &ptr)| !ptr.is_null() && ptr::eq(ptr, p))
            .map(|(index, _)| NodeId {
                index: index as u32,
                generation: d.gens[index],
            })
    }

    /// Looks up a pointer whose backing node is known to be live.
    ///
    /// # Safety
    ///
    /// `p` is a non-null pointer to a live node allocated by this
    /// crate.
    #[cfg(feature = "capi")]
    pub(crate) unsafe fn live_node_id(
        &self,
        p: *mut RawCommon,
    ) -> Option<NodeId> {
        // SAFETY: the caller's contract.
        let index = unsafe { self.slot_of(p) };
        let d = self.d();
        let ptr = *d.ptrs.get(index as usize)?;
        (ptr == p)
            .then_some(NodeId { index, generation: d.gens[index as usize] })
    }

    /// The node's C struct: `exiNode*`, `exiAttr*`, `exiDtd*` or
    /// `exiDoc*` by its kind.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let text = doc.new_text("hello");
    /// assert_eq!(doc.node_id(doc.raw(text)), Some(text));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn raw(&self, n: NodeId) -> *const RawCommon {
        self.p(n)
    }
}
