// src/dom/tree.rs
//
// Reading and changing a document tree
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Reading the tree and changing it: navigation, content, placing, unlinking, adopting, copying and removing nodes.

use super::*;

impl<'g> Document<'g> {
    /// The document node: the parent of the root element.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// assert_eq!(doc.parent(root), Some(doc.document_node()));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn document_node(&self) -> NodeId {
        NodeId { index: 0, generation: 0 }
    }

    /// The root element (`xmlDocGetRootElement`).
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// assert_eq!(doc.root(), Some(root));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn root(&self) -> Option<NodeId> {
        // SAFETY: walking the document's children.
        let mut c = unsafe { (*self.doc_ptr()).children };
        while !c.is_null() {
            // SAFETY: a live child.
            unsafe {
                if (*c).r#type == EXI_ELEMENT_NODE {
                    return Some(self.id(c as *mut RawCommon));
                }
                c = (*c).next;
            }
        }
        None
    }

    /// Makes `element` the root, unlinking the old root
    /// (`xmlDocSetRootElement`); returns the old root, which is still
    /// the document's.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// let next = doc.new_element("next")?;
    /// assert_eq!(doc.set_root(next)?, Some(root));
    /// assert_eq!(doc.root(), Some(next));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn set_root(&mut self, element: NodeId) -> Result<Option<NodeId>> {
        if self.kind(element) != NodeKind::Element {
            return Err(arg("the root must be an element"));
        }
        match self.root() {
            Some(old) if old == element => Ok(None),
            Some(old) => {
                self.replace(old, element)?;
                Ok(Some(old))
            }
            None => {
                self.append_child(self.document_node(), element)?;
                Ok(None)
            }
        }
    }

    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let text = doc.new_text("hello");
    /// assert_eq!(doc.kind(text), exi::dom::NodeKind::Text);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn kind(&self, n: NodeId) -> NodeKind {
        // SAFETY: a live node.
        NodeKind::of(unsafe { (*self.p(n)).r#type })
    }

    /// The parent: an element, the document node, or (for text in an
    /// attribute) an attribute. `None` for the document node and
    /// unlinked nodes.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// # let a = doc.new_child(root, "a", None)?;
    /// # let text = doc.new_text(" ");
    /// # doc.append_child(root, text)?;
    /// # let b = doc.new_child(root, "b", None)?;
    /// assert_eq!(doc.parent(a), Some(root));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn parent(&self, n: NodeId) -> Option<NodeId> {
        // SAFETY: a live node.
        self.opt(unsafe { (*self.p(n)).parent })
    }

    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// # let a = doc.new_child(root, "a", None)?;
    /// # let text = doc.new_text(" ");
    /// # doc.append_child(root, text)?;
    /// # let b = doc.new_child(root, "b", None)?;
    /// assert_eq!(doc.first_child(root), Some(a));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn first_child(&self, n: NodeId) -> Option<NodeId> {
        // SAFETY: a live node.
        self.opt(unsafe { (*self.p(n)).children })
    }

    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// # let a = doc.new_child(root, "a", None)?;
    /// # let text = doc.new_text(" ");
    /// # doc.append_child(root, text)?;
    /// # let b = doc.new_child(root, "b", None)?;
    /// assert_eq!(doc.last_child(root), Some(b));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn last_child(&self, n: NodeId) -> Option<NodeId> {
        // SAFETY: a live node.
        self.opt(unsafe { (*self.p(n)).last })
    }

    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// # let a = doc.new_child(root, "a", None)?;
    /// # let text = doc.new_text(" ");
    /// # doc.append_child(root, text)?;
    /// # let b = doc.new_child(root, "b", None)?;
    /// assert_eq!(doc.next_sibling(a), Some(text));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn next_sibling(&self, n: NodeId) -> Option<NodeId> {
        // SAFETY: a live node.
        self.opt(unsafe { (*self.p(n)).next })
    }

    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// # let a = doc.new_child(root, "a", None)?;
    /// # let text = doc.new_text(" ");
    /// # doc.append_child(root, text)?;
    /// # let b = doc.new_child(root, "b", None)?;
    /// assert_eq!(doc.prev_sibling(b), Some(text));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn prev_sibling(&self, n: NodeId) -> Option<NodeId> {
        // SAFETY: a live node.
        self.opt(unsafe { (*self.p(n)).prev })
    }

    /// The children of `n` in order.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// # let a = doc.new_child(root, "a", None)?;
    /// # let text = doc.new_text(" ");
    /// # doc.append_child(root, text)?;
    /// # let b = doc.new_child(root, "b", None)?;
    /// assert_eq!(doc.children(root).collect::<Vec<_>>(), [a, text, b]);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn children(&self, n: NodeId) -> Children<'_, 'g> {
        Children { doc: self, next: self.first_child(n) }
    }

    pub(super) fn element_from(
        &self,
        mut c: Option<NodeId>,
        forward: bool,
    ) -> Option<NodeId> {
        while let Some(n) = c {
            if self.kind(n) == NodeKind::Element {
                return Some(n);
            }
            c = if forward {
                self.next_sibling(n)
            } else {
                self.prev_sibling(n)
            };
        }
        None
    }

    /// `xmlFirstElementChild`.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// # let a = doc.new_child(root, "a", None)?;
    /// # let text = doc.new_text(" ");
    /// # doc.append_child(root, text)?;
    /// # let b = doc.new_child(root, "b", None)?;
    /// assert_eq!(doc.first_element_child(root), Some(a));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn first_element_child(&self, n: NodeId) -> Option<NodeId> {
        self.element_from(self.first_child(n), true)
    }

    /// `xmlLastElementChild`.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// # let a = doc.new_child(root, "a", None)?;
    /// # let text = doc.new_text(" ");
    /// # doc.append_child(root, text)?;
    /// # let b = doc.new_child(root, "b", None)?;
    /// assert_eq!(doc.last_element_child(root), Some(b));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn last_element_child(&self, n: NodeId) -> Option<NodeId> {
        self.element_from(self.last_child(n), false)
    }

    /// `xmlNextElementSibling`.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// # let a = doc.new_child(root, "a", None)?;
    /// # let text = doc.new_text(" ");
    /// # doc.append_child(root, text)?;
    /// # let b = doc.new_child(root, "b", None)?;
    /// assert_eq!(doc.next_element_sibling(a), Some(b));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn next_element_sibling(&self, n: NodeId) -> Option<NodeId> {
        self.element_from(self.next_sibling(n), true)
    }

    /// `xmlPreviousElementSibling`.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// # let a = doc.new_child(root, "a", None)?;
    /// # let text = doc.new_text(" ");
    /// # doc.append_child(root, text)?;
    /// # let b = doc.new_child(root, "b", None)?;
    /// assert_eq!(doc.prev_element_sibling(b), Some(a));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn prev_element_sibling(&self, n: NodeId) -> Option<NodeId> {
        self.element_from(self.prev_sibling(n), false)
    }

    /// `xmlChildElementCount`.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// # let a = doc.new_child(root, "a", None)?;
    /// # let text = doc.new_text(" ");
    /// # doc.append_child(root, text)?;
    /// # let b = doc.new_child(root, "b", None)?;
    /// assert_eq!(doc.child_element_count(root), 2);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn child_element_count(&self, n: NodeId) -> usize {
        self.children(n).filter(|&c| self.kind(c) == NodeKind::Element).count()
    }

    /// The name of an element or attribute, with its prefix and global
    /// ids; `None` for other nodes.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// assert!(doc.name(root).unwrap().is("", "root"));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn name(&self, n: NodeId) -> Option<Name<'_>> {
        let p = self.p(n);
        // SAFETY: a live node; its held strings live as long as
        // `&self`.
        unsafe {
            let (u, l, ns) = match (*p).r#type {
                EXI_ELEMENT_NODE => {
                    let n = p as *mut RawNode;
                    ((*n).uriId, (*n).localId, (*n).ns)
                }
                EXI_ATTRIBUTE_NODE => {
                    let a = p as *mut RawAttr;
                    ((*a).uriId, (*a).localId, (*a).ns)
                }
                _ => return None,
            };
            if u == NO_ID || l == NO_ID {
                return None;
            }
            let s = self.d().strings;
            let uri_id = StrId::<Uri>::from_raw(u);
            let local_id = StrId::<Local>::from_raw(l);
            let mut name = Name::new(
                s.uris().resolve(uri_id),
                s.locals().resolve(local_id),
            )
            .with_ids(
                None,
                Some(GlobalName { uri: uri_id, local: local_id }),
            )
            .with_pool(s);
            if !ns.is_null() && !(*ns).prefix.is_null() {
                name = name.with_prefix(str_at((*ns).prefix));
            }
            Some(name)
        }
    }

    /// libxml2's `name` field: the local name of an element or
    /// attribute, the target of a PI, `"text"`, `"comment"`, the
    /// DOCTYPE's name, or the entity's name.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// assert_eq!(doc.node_name(root), "root");
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn node_name(&self, n: NodeId) -> &str {
        // SAFETY: a live node; the name lives as long as `&self`.
        unsafe { str_at((*self.p(n)).name) }
    }

    /// The name of an element or attribute as global ids: equal for
    /// equal names in every document and stream sharing these string
    /// tables.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// assert_eq!(doc.global_name(root), doc.lookup_name("", "root"));
    /// assert!(doc.global_name(root).is_some());
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn global_name(&self, n: NodeId) -> Option<GlobalName> {
        let p = self.p(n);
        // SAFETY: a live node.
        let (u, l) = unsafe { raw_ids(p) };
        (u != NO_ID && l != NO_ID).then(|| GlobalName {
            uri: StrId::from_raw(u),
            local: StrId::from_raw(l),
        })
    }

    /// The global ids of a name, if some node holds it: compare with
    /// [`global_name`](Self::global_name) instead of comparing strings.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// assert!(doc.lookup_name("", "root").is_some());
    /// assert!(doc.lookup_name("", "unknown").is_none());
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn lookup_name(&self, uri: &str, local: &str) -> Option<GlobalName> {
        let s = self.d().strings;
        Some(GlobalName {
            uri: s.uris().get(uri)?,
            local: s.locals().get(local)?,
        })
    }
}
