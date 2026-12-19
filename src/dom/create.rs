// src/dom/create.rs
//
// New nodes
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Making nodes. A new node is in no tree until it is put in one.

use super::*;

impl<'g> Document<'g> {
    /// A new element, not yet in the tree (`xmlNewDocNode`). Its
    /// namespace is declared when it is placed, if no declaration in
    /// scope has it.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let element = doc.new_element(("urn:demo", "root"))?;
    /// assert!(doc.name(element).unwrap().is("urn:demo", "root"));
    /// assert_eq!(doc.parent(element), None);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn new_element(&mut self, name: impl AsName) -> Result<NodeId> {
        let name = name.as_name();
        let p = self.alloc_node(EXI_ELEMENT_NODE);
        self.set_name(p, name)?;
        self.want_prefix(p, name.prefix())?;
        Ok(self.id(p))
    }

    /// A new text node (`xmlNewDocText`).
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let text = doc.new_text("hello");
    /// assert_eq!(doc.content(text), "hello");
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn new_text(&mut self, text: &str) -> NodeId {
        let p = self.alloc_text_raw(text);
        self.id(p)
    }

    /// A new text node holding a typed value, as a schema-informed
    /// stream gives it.
    ///
    /// ```
    /// # use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # use exi::{OwnedValue, Value};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let n = doc.new_value(OwnedValue::Int(42));
    /// assert_eq!(doc.value(n), Some(Value::Int(42)));
    /// assert_eq!(doc.content(n), "42");            // text on request
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn new_value(&mut self, value: OwnedValue) -> NodeId {
        let p = self.alloc_value_raw(value);
        self.id(p)
    }

    /// A new comment (`xmlNewDocComment`).
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let node = doc.new_comment("note");
    /// assert_eq!(doc.kind(node), exi::dom::NodeKind::Comment);
    /// assert_eq!(doc.content(node), "note");
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn new_comment(&mut self, text: &str) -> NodeId {
        let p = self.alloc_node(EXI_COMMENT_NODE);
        self.set_text(p, text);
        self.id(p)
    }

    /// A new processing instruction (`xmlNewDocPI`).
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let node = doc.new_pi("target", "data");
    /// assert_eq!(doc.node_name(node), "target");
    /// assert_eq!(doc.content(node), "data");
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn new_pi(&mut self, target: &str, data: &str) -> NodeId {
        let p = self.alloc_node(EXI_PI_NODE);
        let pair = Box::new((cstr(target), cstr(data)));
        // SAFETY: `p` is new; `Payload::Pi` owns both buffers.
        unsafe {
            (*p).name = pair.0.as_ptr();
            (*(p as *mut RawNode)).content = pair.1.as_ptr() as *mut u8;
            let x = extra_mut(p);
            let slot = x.slot;
            x.payload = Payload::Pi(pair);
            self.dm().heap_nodes.push(slot);
        }
        self.id(p)
    }

    /// A new entity reference `&name;`, kept as the reader reported it.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let node = doc.new_entity_ref("example");
    /// assert_eq!(doc.node_name(node), "example");
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn new_entity_ref(&mut self, name: &str) -> NodeId {
        let p = self.alloc_node(EXI_ENTITY_REF_NODE);
        let b = cstr(name);
        // SAFETY: as `new_pi`.
        unsafe {
            (*p).name = b.as_ptr();
            let x = extra_mut(p);
            let slot = x.slot;
            x.payload = Payload::Name(b);
            self.dm().heap_nodes.push(slot);
        }
        self.id(p)
    }

    /// Sets the document type declaration, replacing any before it
    /// (`xmlCreateIntSubset`). It goes before the root element.
    ///
    /// ```
    /// # use exi::{dom::Document, strings::{GlobalConfig, GlobalStrings}, Doctype};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("reading")?;
    /// doc.set_root(root)?;
    /// let dtd = Doctype {
    ///     name: "reading",
    ///     public_id: "",
    ///     system_id: "reading.dtd",
    ///     text: "<!ELEMENT reading EMPTY>",
    /// };
    /// let node = doc.set_doctype(dtd);
    /// assert_eq!(doc.children(doc.document_node()).collect::<Vec<_>>(), [node, root]);
    /// assert_eq!(doc.doctype().unwrap().system_id, "reading.dtd");
    /// assert_eq!(doc.doctype().unwrap().text, "<!ELEMENT reading EMPTY>");
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn set_doctype(&mut self, dt: Doctype<'_>) -> NodeId {
        if let Some(old) = self.doctype_node() {
            self.remove(old);
        }
        let p = self.alloc_dtd(
            cstr(dt.name),
            [cstr(dt.public_id), cstr(dt.system_id), cstr(dt.text)],
        );
        let doc = self.doc_ptr();
        // SAFETY: `p` is a new DTD box; its strings are kept by it.
        unsafe {
            let dtd = &mut *(p as *mut DtdBox);
            dtd.raw.name = dtd.name.as_ptr();
            if !dt.public_id.is_empty() {
                dtd.raw.ExternalID = dtd.ids[0].as_ptr();
            }
            if !dt.system_id.is_empty() {
                dtd.raw.SystemID = dtd.ids[1].as_ptr();
            }
            (*doc).intSubset = p as *mut RawDtd;
            // Before the root element, or last if there is none.
            match self.root() {
                Some(root) => insert_before_raw(self.p(root), p),
                None => append_raw(doc as *mut RawCommon, p),
            }
        }
        self.id(p)
    }

    /// The DOCTYPE, if the document has one.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// assert!(doc.doctype().is_none());
    /// doc.set_doctype(exi::Doctype { name: "root", public_id: "", system_id: "", text: "" });
    /// assert_eq!(doc.doctype().unwrap().name, "root");
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn doctype(&self) -> Option<Doctype<'_>> {
        let n = self.doctype_node()?;
        let p = self.p(n);
        // SAFETY: a live DTD node; its strings live as long as `&self`.
        unsafe {
            let b = &(*(p as *const DtdBox)).ids;
            Some(Doctype {
                name: str_at((*p).name),
                public_id: text_of(&b[0]),
                system_id: text_of(&b[1]),
                text: text_of(&b[2]),
            })
        }
    }

    fn doctype_node(&self) -> Option<NodeId> {
        // SAFETY: the document's own field.
        let p = unsafe { (*self.doc_ptr()).intSubset };
        self.opt(p as *mut RawNode)
    }

    /// A new element appended to `parent`, with `text` as its content
    /// (`xmlNewTextChild`).
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// let child = doc.new_child(root, "child", Some("hello"))?;
    /// assert_eq!(doc.parent(child), Some(root));
    /// assert_eq!(doc.content(child), "hello");
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn new_child(
        &mut self,
        parent: NodeId,
        name: impl AsName,
        text: Option<&str>,
    ) -> Result<NodeId> {
        let e = self.new_element(name)?;
        self.append_child(parent, e)?;
        if let Some(t) = text {
            let t = self.new_text(t);
            self.append_child(e, t)?;
        }
        Ok(e)
    }

    /// Appends a new node to the open element `parent`, or to the
    /// document when none is open.
    #[inline]
    pub(super) fn place(
        &mut self,
        parent: Option<*mut RawNode>,
        p: *mut RawCommon,
    ) {
        let parent = parent.map_or(self.doc_ptr().cast(), |el| el.cast());
        // SAFETY: callers pass a new node of this document and a live
        // element of it.
        unsafe { append_raw(parent, p) };
    }
}
