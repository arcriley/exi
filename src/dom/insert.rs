// src/dom/insert.rs
//
// Adding what events describe
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Adds what each event describes to the open element.

use super::*;
use crate::NsDecl;

impl<'g> DocumentBuilder<'g> {
    #[inline]
    pub(super) fn open_element(&self) -> Result<Option<*mut RawNode>> {
        let Some(&(id, ptr)) = self.stack.last() else {
            return Ok(None);
        };
        if !self.edited {
            return Ok(Some(ptr));
        }
        self.doc.live_ptr(id).map(|p| Some(p.cast())).ok_or_else(|| {
            Error::new(ErrorKind::State, "an open element was removed")
        })
    }

    /// Chooses the open element's namespace, once its declarations are
    /// in.
    #[inline]
    pub(super) fn settle(&mut self, open: Option<*mut RawNode>) -> Result<()> {
        if self.pending {
            self.pending = false;
            if let Some(el) = open {
                self.doc.fix_ns(el, super::Declare::Here)?;
            }
        }
        Ok(())
    }

    #[inline]
    pub(super) fn flush(&mut self, open: Option<*mut RawNode>) -> Result<()> {
        if self.text.is_empty() {
            return Ok(());
        }
        let drop_it = open.is_none()
            || (self.ignore_blanks && super::is_space(&self.text));
        if drop_it {
            self.text.clear();
            return Ok(());
        }
        let tp = self.doc.alloc_text_raw(&self.text);
        self.text.clear();
        // SAFETY: `tp` is a new text node appended to the live open
        // element.
        unsafe { append_raw(open.unwrap() as *mut RawCommon, tp) };
        Ok(())
    }

    /// Adds a leaf made by `make`, after the text before it.
    pub(super) fn leaf(
        &mut self,
        open: Option<*mut RawNode>,
        make: impl FnOnce(&mut Document<'g>) -> NodeId,
    ) -> Result<()> {
        self.flush(open)?;
        self.settle(open)?;
        let n = make(&mut self.doc);
        self.doc.place(open, self.doc.p(n));
        Ok(())
    }

    /// Sets the name and wanted prefix of a new element or attribute.
    pub(super) fn set_name(
        &mut self,
        p: *mut RawCommon,
        name: Name<'_>,
    ) -> Result<()> {
        match name.global_for(self.doc.strings()) {
            Some(g) => self.doc.set_name_global(p, g),
            None => self.doc.set_name(p, name)?,
        }
        if name.prefix().is_some() {
            self.doc.want_prefix(p, name.prefix())?;
        }
        Ok(())
    }

    pub(super) fn start_ev(
        &mut self,
        open: Option<*mut RawNode>,
        name: Name<'_>,
    ) -> Result<()> {
        self.flush(open)?;
        self.settle(open)?;
        let p = self.doc.alloc_node(EXI_ELEMENT_NODE);
        self.set_name(p, name)?;
        let has_prefix = name.prefix().is_some();
        let el = p as *mut RawNode;
        self.doc.place(open, p);
        // SAFETY: the new element, and the open one.
        let need_settle = unsafe {
            (*el).line = self.line.min(u16::MAX as u32) as u16;
            if name.uri().is_empty() {
                self.doc.has_default_ns()
            } else if let Some(par) = open.filter(|&par| {
                !has_prefix
                    && (*par).uriId == (*el).uriId
                    && !(*par).ns.is_null()
                    && (*(*par).ns).prefix.is_null()
            }) {
                // Same default namespace as parent; `ns_ev` will
                // re-enable `pending` if this element declares
                // namespaces of its own.
                (*el).ns = (*par).ns;
                false
            } else {
                true
            }
        };
        self.stack.push((self.doc.id(p), el));
        self.last_attr = ptr::null_mut();
        self.pending = need_settle;
        Ok(())
    }

    pub(super) fn ns_ev(
        &mut self,
        open: Option<*mut RawNode>,
        d: &NsDecl<'_>,
    ) -> Result<()> {
        let el = open.ok_or_else(|| {
            Error::new(ErrorKind::State, "a namespace outside an element")
        })?;
        let prefix = (!d.prefix.is_empty()).then_some(d.prefix);
        if prefix == Some("xml") {
            return Ok(());
        }
        let ns = self.doc.declare_raw(el, prefix, d.uri)?;
        if d.local_element_ns {
            // SAFETY: the open element.
            unsafe { (*el).ns = ns };
        }
        self.pending = true;
        Ok(())
    }

    pub(super) fn attribute_ev(
        &mut self,
        open: Option<*mut RawNode>,
        name: Name<'_>,
        v: &Value<'_>,
    ) -> Result<()> {
        super::check_attribute_name(name)?;
        self.settle(open)?;
        let el = open.ok_or_else(|| {
            Error::new(ErrorKind::State, "an attribute outside an element")
        })?;
        let (a, tp) = self.doc.alloc_attr_and_text();
        self.set_name(a, name)?;
        let attr_ptr = a as *mut RawAttr;
        // SAFETY: a new attribute on the open element. `last_attr` is
        // invalidated on `document_mut` and element changes.
        unsafe {
            if !self.last_attr.is_null() {
                (*self.last_attr).next = attr_ptr;
                (*attr_ptr).prev = self.last_attr;
                (*attr_ptr).parent = el;
            } else {
                super::append_attr_raw(el, attr_ptr);
            }
        }
        self.last_attr = attr_ptr;
        if !name.uri().is_empty() {
            self.doc.fix_attr_ns(attr_ptr, super::Declare::Here)?;
        }
        self.doc.set_value(tp, v);
        // SAFETY: a new text node under the new attribute.
        unsafe { append_raw(a, tp) };
        Ok(())
    }

    pub(super) fn characters(
        &mut self,
        open: Option<*mut RawNode>,
        v: &Value<'_>,
    ) -> Result<()> {
        let Some(el) = open else {
            return Ok(()); // whitespace around the root element
        };
        self.settle(open)?;
        match v {
            Value::Str(s) => self.text.push_str(s),
            v => {
                self.flush(open)?;
                let tp = self.doc.alloc_value_ref_raw(v);
                // SAFETY: a new text node appended to the live open
                // element.
                unsafe { append_raw(el as *mut RawCommon, tp) };
            }
        }
        Ok(())
    }
}
