// src/dom/repair.rs
//
// Namespaces of moved nodes
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Makes the names of a moved node right again: each uses a
//! declaration that is in scope where the node is now.

use super::*;

impl<'g> Document<'g> {
    /// Points an element's `ns` at a declaration in scope for its URI.
    /// When none is in scope, `mode` says where one is declared, if
    /// anywhere.
    pub(super) fn fix_ns(
        &mut self,
        el: *mut RawNode,
        mode: Declare,
    ) -> Result<()> {
        // SAFETY: a live element.
        unsafe {
            let uri = name_str::<Uri>(self.d().strings, (*el).uriId);
            if uri.is_empty() {
                (*el).ns = ptr::null_mut();
                // An element in no namespace under a default namespace
                // needs xmlns="".
                if mode != Declare::No
                    && self.d().has_default_ns
                    && self
                        .find_ns(el, None)
                        .is_some_and(|ns| !str_at((*ns).href).is_empty())
                {
                    self.declare_raw(el, None, "")?;
                }
                return Ok(());
            }
            // The declaration it has, if still in scope and right.
            let cur = (*el).ns;
            if !cur.is_null()
                && str_at((*cur).href) == uri
                && self.find_ns(el, ns_prefix(cur)) == Some(cur)
            {
                return Ok(());
            }
            // The wanted prefix if it is bound to this URI here; else
            // any binding of the URI; else a new declaration on the
            // element.
            let wanted = self.want_prefix_str(el as *mut RawCommon);
            let found = wanted
                .and_then(|p| {
                    self.find_ns(el, Some(p))
                        .filter(|&ns| str_at((*ns).href) == uri)
                })
                .or_else(|| self.find_ns_by_href(el, uri, false));
            let ns = match found {
                Some(ns) => ns,
                None if mode == Declare::No => {
                    (*el).ns = ptr::null_mut();
                    return Ok(());
                }
                // A prefixed declaration goes on the host (a copy's
                // root, as libxml2 puts it); a default one on the
                // element itself, since declaring a default on an
                // ancestor would change that ancestor's own
                // meaning.
                None => match wanted {
                    Some(p) => self.declare_prefixed(el, mode, p, uri)?,
                    None if !self.declares_prefix(el, None) => {
                        self.declare_raw(el, None, uri)?
                    }
                    None => {
                        let p = self.free_prefix(el);
                        self.declare_prefixed(el, mode, &p, uri)?
                    }
                },
            };
            (*el).ns = ns;
            // A declaration made for the element's own name goes first:
            // `<x xmlns="…" xmlns:a="…">`, as people write it.
            if (*el).nsDef != ns
                && self.declares_prefix(el, ns_prefix(ns))
                && (*ns).next.is_null()
            {
                let mut d = (*el).nsDef;
                while (*d).next != ns {
                    d = (*d).next;
                }
                (*d).next = ptr::null_mut();
                (*ns).next = (*el).nsDef;
                (*el).nsDef = ns;
            }
        }
        Ok(())
    }

    /// Declares `prefix` for `uri` where `mode` says, so that it is in
    /// scope at `el`: on the host, or on `el` when the host's
    /// declaration would not reach it or the host already uses the
    /// prefix.
    pub(super) fn declare_prefixed(
        &mut self,
        el: *mut RawNode,
        mode: Declare,
        prefix: &str,
        uri: &str,
    ) -> Result<*mut RawNs> {
        let host = match mode {
            Declare::At(h) => h,
            _ => el,
        };
        if host != el && !self.declares_prefix(host, Some(prefix)) {
            let ns = self.declare_raw(host, Some(prefix), uri)?;
            if self.find_ns(el, Some(prefix)) == Some(ns) {
                return Ok(ns);
            }
        }
        // `el` already declares this prefix for another URI: use a new
        // prefix.
        if self.declares_prefix(el, Some(prefix)) {
            let p = self.free_prefix(el);
            return self.declare_raw(el, Some(&p), uri);
        }
        self.declare_raw(el, Some(prefix), uri)
    }

    /// Whether `el` itself declares `prefix`.
    pub(super) fn declares_prefix(
        &self,
        el: *mut RawNode,
        prefix: Option<&str>,
    ) -> bool {
        // SAFETY: walking a live element's declarations.
        unsafe { list((*el).nsDef).any(|d| ns_prefix(d) == prefix) }
    }

    pub(super) fn free_prefix(&mut self, el: *mut RawNode) -> String {
        loop {
            let d = self.dm();
            d.ns_count += 1;
            let p = alloc::format!("ns{}", d.ns_count);
            if self.find_ns(el, Some(&p)).is_none() {
                return p;
            }
        }
    }

    /// As [`fix_ns`](Self::fix_ns) for an attribute: a prefixed declaration, since the
    /// default namespace does not apply to attributes.
    pub(super) fn fix_attr_ns(
        &mut self,
        a: *mut RawAttr,
        mode: Declare,
    ) -> Result<()> {
        // SAFETY: a live attribute on a live element.
        unsafe {
            let uri = name_str::<Uri>(self.d().strings, (*a).uriId);
            if uri.is_empty() {
                (*a).ns = ptr::null_mut();
                return Ok(());
            }
            if uri == XML_NS {
                (*a).ns = self.xml_ns()?;
                return Ok(());
            }
            let el = (*a).parent;
            if el.is_null() {
                (*a).ns = ptr::null_mut();
                return Ok(());
            }
            let cur = (*a).ns;
            if !cur.is_null()
                && !(*cur).prefix.is_null()
                && str_at((*cur).href) == uri
                && self.find_ns(el, Some(str_at((*cur).prefix))) == Some(cur)
            {
                return Ok(());
            }
            let wanted = self.want_prefix_str(a as *mut RawCommon);
            let found = wanted
                .and_then(|p| {
                    self.find_ns(el, Some(p))
                        .filter(|&ns| str_at((*ns).href) == uri)
                })
                .or_else(|| self.find_ns_by_href(el, uri, true));
            let ns = match found {
                Some(ns) => ns,
                None if mode == Declare::No => {
                    (*a).ns = ptr::null_mut();
                    return Ok(());
                }
                None => match wanted {
                    Some(p) if self.find_ns(el, Some(p)).is_none() => {
                        self.declare_prefixed(el, mode, p, uri)?
                    }
                    _ => {
                        let p = self.free_prefix(el);
                        self.declare_prefixed(el, mode, &p, uri)?
                    }
                },
            };
            (*a).ns = ns;
        }
        Ok(())
    }

    /// `fix_ns` for an element, its attributes and every element inside
    /// it.
    pub(super) fn fix_ns_tree(
        &mut self,
        el: *mut RawNode,
        mode: Declare,
    ) -> Result<()> {
        // SAFETY: the subtree stays live and namespace repair edits
        // declarations and bindings without changing the tree links.
        unsafe {
            for element in subtree_elements(el) {
                self.fix_ns(element, mode)?;
                for attr in list((*element).properties) {
                    self.fix_attr_ns(attr, mode)?;
                }
            }
        }
        Ok(())
    }

    /// Whether `p` is in the document's tree (not unlinked, nor inside
    /// something unlinked).
    pub(super) fn in_tree(&self, p: *mut RawCommon) -> bool {
        let mut c = p;
        // SAFETY: walking live parents.
        unsafe {
            while !(*c).parent.is_null() {
                c = (*c).parent as *mut RawCommon;
            }
        }
        c == self.doc_ptr() as *mut RawCommon
    }

    /// How to declare missing namespaces for an element now at `p`: on
    /// the element when it is in the tree; not at all while it is
    /// detached (its declarations are chosen when it is placed).
    pub(super) fn mode_at(&self, p: *mut RawCommon) -> Declare {
        if self.in_tree(p) { Declare::Here } else { Declare::No }
    }
}
