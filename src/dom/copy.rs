// src/dom/copy.rs
//
// Copies of nodes
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Copies of nodes, in one document or from another.

use super::*;

impl<'g> Document<'g> {
    /// A copy of `n` in this document, unlinked: with everything inside
    /// it when `deep`, else with its attributes and namespace
    /// declarations only (`xmlCopyNode` with `extended` 1 or 2).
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
    /// let deep = doc.copy(root, true)?;
    /// let shallow = doc.copy(root, false)?;
    /// assert_eq!(doc.children(deep).count(), 2);
    /// assert_eq!(doc.children(shallow).count(), 0);
    /// assert_eq!(doc.parent(deep), None);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn copy(&mut self, n: NodeId, deep: bool) -> Result<NodeId> {
        let p = self.p(n);
        let src_strings = self.d().strings;
        // SAFETY: `p` is a live node of this document; copying reads it
        // and allocates new nodes, which moves no existing node.
        let c = unsafe { self.copy_raw(src_strings, p, deep)? };
        Ok(self.id(c))
    }

    /// A copy of `n` from another document, unlinked in this one
    /// (`xmlDocCopyNode`). Names are interned in this document's string
    /// tables.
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
    /// let mut other = Document::new(&strings);
    /// let copy = other.import(&doc, root, true)?;
    /// assert_eq!(other.children(copy).count(), 2);
    /// assert_eq!(doc.children(root).count(), 2);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn import(
        &mut self,
        from: &Document<'_>,
        n: NodeId,
        deep: bool,
    ) -> Result<NodeId> {
        let p = from.p(n);
        // SAFETY: `p` is a live node of `from`, which is borrowed for
        // the call.
        let c = unsafe { self.copy_raw(from.d().strings, p, deep)? };
        Ok(self.id(c))
    }

    /// A copy whose namespaces are complete: what the copy needs and
    /// does not declare itself is declared on its root, as libxml2's
    /// `xmlCopyNode` does.
    ///
    /// # Safety
    ///
    /// `src` is a live node of some document using `src_strings` that
    /// stays borrowed for the call.
    pub(super) unsafe fn copy_raw(
        &mut self,
        src_strings: &GlobalStrings,
        src: *mut RawCommon,
        deep: bool,
    ) -> Result<*mut RawCommon> {
        // SAFETY: the caller's contract.
        let c = unsafe { self.copy_node(src_strings, src, deep)? };
        // SAFETY: the new copy.
        if unsafe { (*c).r#type } == EXI_ELEMENT_NODE {
            let el = c as *mut RawNode;
            if let Err(e) = self.fix_ns_tree(el, Declare::At(el)) {
                // SAFETY: the new copy, unlinked.
                unsafe { self.free_raw(c) };
                return Err(e);
            }
        }
        Ok(c)
    }

    /// A copy of `src`; one that fails frees what it made.
    ///
    /// # Safety
    ///
    /// As [`copy_raw`](Self::copy_raw).
    pub(super) unsafe fn copy_node(
        &mut self,
        src_strings: &GlobalStrings,
        src: *mut RawCommon,
        deep: bool,
    ) -> Result<*mut RawCommon> {
        let mut made = ptr::null_mut();
        // SAFETY: the caller's contract.
        let r = unsafe { self.copy_into(src_strings, src, deep, &mut made) };
        if r.is_err() && !made.is_null() {
            // SAFETY: the new node, unlinked.
            unsafe { self.free_raw(made) };
        }
        r
    }

    /// # Safety
    ///
    /// As [`copy_raw`](Self::copy_raw). `made` gets the new node as
    /// soon as there is one.
    unsafe fn copy_into(
        &mut self,
        src_strings: &GlobalStrings,
        src: *mut RawCommon,
        deep: bool,
        made: &mut *mut RawCommon,
    ) -> Result<*mut RawCommon> {
        // SAFETY: reads of the live source; the new nodes are ours.
        unsafe {
            let t = (*src).r#type;
            let new = match t {
                EXI_ELEMENT_NODE => {
                    let s = src as *mut RawNode;
                    let e = self.alloc_node(EXI_ELEMENT_NODE);
                    *made = e;
                    self.copy_name(src_strings, src, e)?;
                    let el = e as *mut RawNode;
                    for ns in list((*s).nsDef) {
                        self.declare_raw(
                            el,
                            ns_prefix(ns),
                            str_at((*ns).href),
                        )?;
                    }
                    for a in list((*s).properties) {
                        let ac =
                            self.copy_node(src_strings, a.cast(), true)?;
                        append_attr_raw(el, ac as *mut RawAttr);
                    }
                    e
                }
                EXI_ATTRIBUTE_NODE => {
                    let a = self.alloc_attr();
                    *made = a;
                    self.copy_name(src_strings, src, a)?;
                    a
                }
                EXI_TEXT_NODE | EXI_CDATA_SECTION_NODE => {
                    return Ok(
                        self.alloc_value_ref_raw(&extra(src).as_value())
                    );
                }
                EXI_COMMENT_NODE => {
                    let s = extra(src).text();
                    let n = self.new_comment(s);
                    return Ok(self.p(n));
                }
                EXI_PI_NODE => {
                    let s = extra(src).text();
                    let n = self.new_pi(str_at((*src).name), s);
                    return Ok(self.p(n));
                }
                EXI_ENTITY_REF_NODE => {
                    let n = self.new_entity_ref(str_at((*src).name));
                    return Ok(self.p(n));
                }
                _ => return Err(arg("this kind of node is not copied")),
            };
            if deep || t == EXI_ATTRIBUTE_NODE {
                for c in list((*src).children) {
                    let cc = self.copy_node(src_strings, c.cast(), true)?;
                    append_raw(new, cc);
                }
            }
            Ok(new)
        }
    }

    /// Gives `to` the name of `src`, and the prefix it has there as the
    /// wanted one.
    ///
    /// # Safety
    ///
    /// `src` is a live element or attribute using `src_strings`, `to` a
    /// new one of this document.
    unsafe fn copy_name(
        &mut self,
        src_strings: &GlobalStrings,
        src: *mut RawCommon,
        to: *mut RawCommon,
    ) -> Result<()> {
        // SAFETY: the caller's contract.
        unsafe {
            let strings = self.d().strings;
            let (u, l) = raw_ids(src);
            if ptr::eq(src_strings, strings) && u != NO_ID && l != NO_ID {
                let (uid, lid) = (StrId::from_raw(u), StrId::from_raw(l));
                self.hold(uid);
                self.hold(lid);
                Self::install_name_ids(to, strings, uid, lid);
            } else {
                let uri = name_str::<Uri>(src_strings, u);
                let local = name_str::<Local>(src_strings, l);
                self.set_name(to, Name::new(uri, local))?;
            }
            let ns = *ns_field(src);
            if !ns.is_null() {
                self.want_prefix(to, ns_prefix(ns))?;
            }
        }
        Ok(())
    }
}
