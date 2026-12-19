// src/dom/edit.rs
//
// Changes to the tree
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Putting nodes in the tree, moving them and taking them out.

use super::*;

impl<'g> Document<'g> {
    /// Whether `child` may go under `parent`.
    pub(super) fn check_place(
        &self,
        parent: *mut RawCommon,
        child: *mut RawCommon,
    ) -> Result<()> {
        // SAFETY: live nodes.
        unsafe {
            let ok = match ((*parent).r#type, (*child).r#type) {
                (_, EXI_DOCUMENT_NODE | EXI_ATTRIBUTE_NODE)
                | (EXI_ELEMENT_NODE, EXI_DTD_NODE) => false,
                (EXI_DOCUMENT_NODE, EXI_ELEMENT_NODE) => {
                    let root = self.root().map(|r| self.p(r));
                    root.is_none() || root == Some(child)
                }
                (
                    EXI_DOCUMENT_NODE,
                    EXI_COMMENT_NODE | EXI_PI_NODE | EXI_DTD_NODE,
                )
                | (EXI_ELEMENT_NODE, _)
                | (EXI_ATTRIBUTE_NODE, EXI_TEXT_NODE | EXI_ENTITY_REF_NODE) => {
                    true
                }
                _ => false,
            };
            if !ok {
                return Err(arg("this kind of node cannot go there"));
            }
            // No cycles: `child` must not be `parent` or an ancestor of
            // it.
            let mut a = parent;
            while !a.is_null() {
                if a == child {
                    return Err(arg("a node cannot go inside itself"));
                }
                a = (*a).parent as *mut RawCommon;
            }
        }
        Ok(())
    }

    /// Appends `child` as the last child of `parent`, moving it from
    /// wherever it was (`xmlAddChild`, without merging text).
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// let child = doc.new_element("child")?;
    /// doc.append_child(root, child)?;
    /// assert_eq!(doc.parent(child), Some(root));
    /// assert!(doc.append_child(child, root).is_err());
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn append_child(
        &mut self,
        parent: NodeId,
        child: NodeId,
    ) -> Result<()> {
        let (pp, cp) = (self.p(parent), self.p(child));
        self.check_place(pp, cp)?;
        // SAFETY: live nodes of this document, checked above.
        unsafe {
            unlink_raw(cp);
            append_raw(pp, cp);
        }
        self.placed(cp)
    }

    /// Inserts `new` before `sibling` (`xmlAddPrevSibling`).
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// let a = doc.new_element("a")?;
    /// let b = doc.new_element("b")?;
    /// doc.append_child(root, a)?;
    /// doc.append_child(root, b)?;
    /// doc.insert_before(a, b)?;
    /// assert_eq!(doc.children(root).collect::<Vec<_>>(), [b, a]);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn insert_before(
        &mut self,
        sibling: NodeId,
        new: NodeId,
    ) -> Result<()> {
        self.insert_beside(sibling, new, insert_before_raw)
    }

    /// Inserts `new` after `sibling` (`xmlAddNextSibling`).
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// let a = doc.new_element("a")?;
    /// let b = doc.new_element("b")?;
    /// doc.append_child(root, a)?;
    /// doc.append_child(root, b)?;
    /// doc.insert_after(b, a)?;
    /// assert_eq!(doc.children(root).collect::<Vec<_>>(), [b, a]);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn insert_after(
        &mut self,
        sibling: NodeId,
        new: NodeId,
    ) -> Result<()> {
        self.insert_beside(sibling, new, insert_after_raw)
    }

    /// Moves `new` beside `sibling`, linked there by `link`.
    fn insert_beside(
        &mut self,
        sibling: NodeId,
        new: NodeId,
        link: unsafe fn(*mut RawCommon, *mut RawCommon),
    ) -> Result<()> {
        let (sp, np) = (self.p(sibling), self.p(new));
        if sp == np {
            return Ok(());
        }
        // SAFETY: as `append_child`.
        let parent = unsafe { (*sp).parent as *mut RawCommon };
        if parent.is_null() {
            return Err(arg("the sibling is not in the tree"));
        }
        self.check_place(parent, np)?;
        // SAFETY: as `append_child`.
        unsafe {
            unlink_raw(np);
            link(sp, np);
        }
        self.placed(np)
    }

    /// After a move: namespaces of moved elements are found again in
    /// their new scope.
    pub(super) fn placed(&mut self, p: *mut RawCommon) -> Result<()> {
        // SAFETY: a live node.
        if unsafe { (*p).r#type } == EXI_ELEMENT_NODE {
            let mode = self.mode_at(p);
            self.fix_ns_tree(p as *mut RawNode, mode)?;
        }
        Ok(())
    }

    /// Takes `n` out of the tree (`xmlUnlinkNode`). It stays the
    /// document's: put it back with `append_child` and the like, or
    /// free it with `remove`.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// let a = doc.new_element("a")?;
    /// let b = doc.new_element("b")?;
    /// doc.append_child(root, a)?;
    /// doc.append_child(root, b)?;
    /// doc.unlink(a);
    /// assert_eq!(doc.parent(a), None);
    /// assert!(doc.contains(a));
    /// assert_eq!(doc.first_child(root), Some(b));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn unlink(&mut self, n: NodeId) {
        let p = self.p(n);
        if n.index == 0 {
            return;
        }
        // SAFETY: a live node of this document.
        unsafe { unlink_raw(p) }
        self.detach_ns(p);
    }

    /// After an unlink: namespace pointers from the subtree to
    /// declarations outside it are dropped (and the prefix remembered),
    /// so they cannot dangle if those declarations are freed. Placing
    /// the subtree finds its declarations again.
    pub(super) fn detach_ns(&mut self, p: *mut RawCommon) {
        // SAFETY: walking a live, unlinked subtree.
        unsafe {
            match (*p).r#type {
                EXI_ATTRIBUTE_NODE => self.leave_ns(p, &[]),
                EXI_ELEMENT_NODE => {
                    let root = p as *mut RawNode;
                    let mut inside: Vec<*mut RawNs> = Vec::new();
                    collect_ns(root, &mut inside);
                    for e in subtree_elements(root) {
                        self.leave_ns(e as *mut RawCommon, &inside);
                        for a in list((*e).properties) {
                            self.leave_ns(a as *mut RawCommon, &inside);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// Drops the namespace pointer of an element or attribute, and
    /// remembers the prefix, unless the declaration is one of `inside`
    /// or the document's own for `xml`.
    ///
    /// # Safety
    ///
    /// `p` is a live element or attribute, its declaration live.
    unsafe fn leave_ns(&mut self, p: *mut RawCommon, inside: &[*mut RawNs]) {
        // SAFETY: the caller's contract.
        unsafe {
            let field = ns_field(p);
            let ns = *field;
            if ns.is_null()
                || ns == (*self.doc_ptr()).oldNs
                || inside.contains(&ns)
            {
                return;
            }
            let prefix = (*(ns as *const NsBox<'g>)).prefix.as_ref();
            self.want_prefix_id(p, prefix.map(|h| h.id()));
            *field = ptr::null_mut();
        }
    }

    /// Unlinks and frees `n` and everything inside it (`xmlUnlinkNode`
    /// and `xmlFreeNode`). Its id and the ids inside it are no longer
    /// valid.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// let a = doc.new_element("a")?;
    /// let b = doc.new_element("b")?;
    /// doc.append_child(root, a)?;
    /// doc.append_child(root, b)?;
    /// doc.remove(a);
    /// assert!(!doc.contains(a));
    /// assert_eq!(doc.first_child(root), Some(b));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn remove(&mut self, n: NodeId) {
        if n.index == 0 {
            return;
        }
        let p = self.p(n);
        // SAFETY: a live node of this document, unlinked first and
        // freed once.
        unsafe {
            unlink_raw(p);
            self.free_raw(p);
        }
    }

    /// Frees a tree whose nodes are this document's.
    ///
    /// # Safety
    ///
    /// `p` is a live, unlinked node of this document.
    pub(crate) unsafe fn free_raw(&mut self, p: *mut RawCommon) {
        // SAFETY: all descendants are live and belong to this document.
        // Unlink each non-root leaf before freeing it, then resume at
        // the live parent. The caller already unlinked the root.
        unsafe {
            let mut node = p;
            loop {
                if !(*node).children.is_null() {
                    node = (*node).children.cast();
                    continue;
                }
                if (*node).r#type == EXI_ELEMENT_NODE {
                    let el = node.cast::<RawNode>();
                    if !(*el).properties.is_null() {
                        node = (*el).properties.cast();
                        continue;
                    }
                    let ns =
                        core::mem::replace(&mut (*el).nsDef, ptr::null_mut());
                    free_ns_list(ns);
                }
                let kind = (*node).r#type;
                if kind == EXI_DTD_NODE
                    && (*self.doc_ptr()).intSubset == node.cast()
                {
                    (*self.doc_ptr()).intSubset = ptr::null_mut();
                }
                let done = node == p;
                let parent = (*node).parent.cast::<RawCommon>();
                if !done {
                    unlink_raw(node);
                }
                let d = self.dm();
                d.release_slot(node_slot(node));
                drop_node_payload(node);
                if kind != EXI_DTD_NODE {
                    d.arena.free_slot(node);
                }
                if done {
                    break;
                }
                node = parent;
            }
        }
    }

    /// Puts `new` where `old` is; `old` is unlinked and stays the
    /// document's (`xmlReplaceNode`).
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// let a = doc.new_element("a")?;
    /// let b = doc.new_element("b")?;
    /// doc.append_child(root, a)?;
    /// doc.append_child(root, b)?;
    /// let new = doc.new_element("c")?;
    /// doc.replace(a, new)?;
    /// assert_eq!(doc.children(root).collect::<Vec<_>>(), [new, b]);
    /// assert_eq!(doc.parent(a), None);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn replace(&mut self, old: NodeId, new: NodeId) -> Result<()> {
        if old == new {
            return Ok(());
        }
        let (op, np) = (self.p(old), self.p(new));
        // SAFETY: live nodes of this document. `old` comes out first,
        // so a new root can replace the old one; if `new` cannot go
        // there, `old` goes back.
        unsafe {
            let parent = (*op).parent as *mut RawCommon;
            let mut next = (*op).next as *mut RawCommon;
            if next == np {
                next = (*np).next as *mut RawCommon;
            }
            if parent.is_null() {
                return Err(arg("the node to replace is not in the tree"));
            }
            unlink_raw(op);
            let placed = self.check_place(parent, np);
            let target = if placed.is_ok() { np } else { op };
            if target == np {
                unlink_raw(np);
            }
            if next.is_null() {
                append_raw(parent, target);
            } else {
                insert_before_raw(next, target);
            }
            placed?;
        }
        self.detach_ns(op);
        self.placed(np)
    }
}
