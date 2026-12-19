// src/dom/content.rs
//
// Values and text of nodes
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Values and text of nodes: reading, replacing and adding to them.

use super::*;

impl<'g> Document<'g> {
    /// The value of a text node, typed when it came typed; for an
    /// attribute, its value. `None` for other nodes.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let node = doc.new_value(exi::OwnedValue::Int(7));
    /// assert!(matches!(doc.value(node), Some(exi::Value::Int(7))));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn value(&self, n: NodeId) -> Option<Value<'_>> {
        let p = self.p(n);
        // SAFETY: a live node; values live as long as `&self`.
        unsafe {
            match (*p).r#type {
                EXI_TEXT_NODE | EXI_CDATA_SECTION_NODE => {
                    Some(extra(p).as_value())
                }
                EXI_ATTRIBUTE_NODE => {
                    let c = (*p).children;
                    if c.is_null() {
                        Some(Value::Str(""))
                    } else if (*c).next.is_null() {
                        self.value(self.id(c as *mut RawCommon))
                    } else {
                        None
                    }
                }
                _ => None,
            }
        }
    }

    /// Text content (`xmlNodeGetContent`): for an element, the document
    /// or an attribute, the text of every text node inside it, in
    /// order; for a text node, its value as text; for a comment or PI,
    /// its data.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// doc.new_child(root, "a", Some("one"))?;
    /// doc.new_child(root, "b", Some("two"))?;
    /// assert_eq!(doc.content(root), "onetwo");
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn content(&self, n: NodeId) -> String {
        let mut out = String::new();
        self.content_into(self.p(n), &mut out);
        out
    }

    pub(super) fn content_into(&self, p: *mut RawCommon, out: &mut String) {
        // SAFETY: walking live nodes.
        unsafe {
            match (*p).r#type {
                EXI_TEXT_NODE
                | EXI_CDATA_SECTION_NODE
                | EXI_COMMENT_NODE
                | EXI_PI_NODE => match extra(p).as_value() {
                    Value::Str(s) => out.push_str(s),
                    v => out.push_str(
                        &crate::engine::lexical_string(&v).unwrap_or_default(),
                    ),
                },
                EXI_ELEMENT_NODE | EXI_DOCUMENT_NODE | EXI_ATTRIBUTE_NODE => {
                    let mut c = (*p).children;
                    while !c.is_null() {
                        if !matches!(
                            (*c).r#type,
                            EXI_COMMENT_NODE | EXI_PI_NODE
                        ) {
                            self.content_into(c as *mut RawCommon, out);
                        }
                        c = (*c).next;
                    }
                }
                _ => {}
            }
        }
    }

    /// Whether `n` is a text node of whitespace only
    /// (`xmlIsBlankNode`).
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
    /// assert!(doc.is_blank(text));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn is_blank(&self, n: NodeId) -> bool {
        self.kind(n) == NodeKind::Text
            && matches!(self.value(n), Some(Value::Str(s)) if is_space(s))
    }

    /// Replaces the content (`xmlNodeSetContent`): an element's or
    /// attribute's children become one text node; a text, comment or PI
    /// node gets this text.
    ///
    /// ```
    /// # use exi::{dom::Document, strings::{GlobalConfig, GlobalStrings}, OwnedValue, Value};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let node = doc.new_text("warm");
    /// doc.set_content_value(node, OwnedValue::Int(21))?;
    /// assert_eq!(doc.value(node), Some(Value::Int(21)));
    /// assert_eq!(doc.content(node), "21");
    /// doc.set_content(node, "cool")?;
    /// assert_eq!(doc.value(node), Some(Value::Str("cool")));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn set_content(&mut self, n: NodeId, text: &str) -> Result<()> {
        self.set_content_value(n, OwnedValue::Str(text.into()))
    }

    /// As [`set_content`](Self::set_content), with a typed value.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let node = doc.new_text("old");
    /// doc.set_content_value(node, exi::OwnedValue::Int(2))?;
    /// assert!(matches!(doc.value(node), Some(exi::Value::Int(2))));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn set_content_value(
        &mut self,
        n: NodeId,
        v: OwnedValue,
    ) -> Result<()> {
        let p = self.p(n);
        // SAFETY: a live node.
        match unsafe { (*p).r#type } {
            EXI_TEXT_NODE | EXI_CDATA_SECTION_NODE => self.set_typed(p, v),
            EXI_COMMENT_NODE | EXI_PI_NODE => match v {
                OwnedValue::Str(s) => self.set_text(p, &s),
                v => {
                    let s = crate::engine::lexical_string(&v.as_value())?;
                    self.set_text(p, &s)
                }
            },
            EXI_ELEMENT_NODE | EXI_ATTRIBUTE_NODE => {
                // SAFETY: freeing this node's children, unlinked first.
                unsafe {
                    while !(*p).children.is_null() {
                        let c = (*p).children as *mut RawCommon;
                        unlink_raw(c);
                        self.free_raw(c);
                    }
                }
                let t = self.new_value(v);
                let tp = self.p(t);
                // SAFETY: a new text node under a live element or
                // attribute.
                unsafe { append_raw(p, tp) };
            }
            _ => return Err(arg("this kind of node has no content")),
        }
        Ok(())
    }

    /// Appends text (`xmlNodeAddContent`): to a text node's text, or to
    /// an element's last child when that is text, else as a new text
    /// node.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let node = doc.new_text("one");
    /// doc.add_content(node, " two")?;
    /// assert_eq!(doc.content(node), "one two");
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn add_content(&mut self, n: NodeId, text: &str) -> Result<()> {
        let p = self.p(n);
        match self.kind(n) {
            NodeKind::Text
            | NodeKind::Comment
            | NodeKind::ProcessingInstruction => {
                let mut s = self.content(n);
                s.push_str(text);
                self.set_content(n, &s)
            }
            NodeKind::Element | NodeKind::Attribute => {
                // SAFETY: a live node.
                let last = unsafe { (*p).last };
                match self.opt(last) {
                    Some(l) if self.kind(l) == NodeKind::Text => {
                        self.add_content(l, text)
                    }
                    _ => {
                        let t = self.new_text(text);
                        let tp = self.p(t);
                        // SAFETY: a new text node under a live element
                        // or attribute.
                        unsafe { append_raw(p, tp) };
                        Ok(())
                    }
                }
            }
            _ => Err(arg("this kind of node has no content")),
        }
    }
}
