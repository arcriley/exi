// src/dom/ns.rs
//
// Namespaces of a document tree
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Namespace declarations: making them, finding them in scope, and choosing one for each element and attribute.

use super::*;

impl<'g> Document<'g> {
    /// Declares `prefix` (`None` for the default namespace) for `uri`
    /// on an element (`xmlNewNs`). Declaring a prefix the element
    /// already declares for another URI is `ErrorKind::Arg`.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// doc.declare_ns(root, Some("p"), "urn:demo")?;
    /// assert!(doc.declare_ns(root, Some("p"), "urn:other").is_err());
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn declare_ns(
        &mut self,
        element: NodeId,
        prefix: Option<&str>,
        uri: &str,
    ) -> Result<()> {
        let el = self.p(element);
        // SAFETY: a live node.
        if unsafe { (*el).r#type } != EXI_ELEMENT_NODE {
            return Err(arg("namespaces are declared on elements"));
        }
        self.declare_raw(el as *mut RawNode, prefix, uri)?;
        let mode = self.mode_at(el);
        self.fix_ns_tree(el as *mut RawNode, mode)
    }

    pub(super) fn declare_raw(
        &mut self,
        el: *mut RawNode,
        prefix: Option<&str>,
        uri: &str,
    ) -> Result<*mut RawNs> {
        let prefix = prefix.filter(|p| !p.is_empty());
        if prefix == Some("xml")
            || prefix == Some("xmlns")
            || uri == XMLNS_NS
            || (uri == XML_NS && prefix != Some("xml"))
        {
            return Err(arg(
                "the xml and xmlns prefixes and namespaces are reserved",
            ));
        }
        if prefix.is_some() && uri.is_empty() {
            return Err(arg("a prefix cannot be declared for no namespace"));
        }
        // SAFETY: walking a live element's declarations.
        unsafe {
            let mut last: *mut RawNs = ptr::null_mut();
            for ns in list((*el).nsDef) {
                if ns_prefix(ns) == prefix {
                    return if str_at((*ns).href) == uri {
                        Ok(ns)
                    } else {
                        Err(arg("the element already declares this prefix"))
                    };
                }
                last = ns;
            }
            let new = self.new_ns(prefix, uri)?;
            if prefix.is_none() && !uri.is_empty() {
                self.dm().has_default_ns = true;
            }
            if last.is_null() {
                (*el).nsDef = new;
                let slot = node_slot(el as *mut RawCommon);
                self.dm().heap_nodes.push(slot);
            } else {
                (*last).next = new;
            }
            Ok(new)
        }
    }

    pub(super) fn new_ns(
        &mut self,
        prefix: Option<&str>,
        uri: &str,
    ) -> Result<*mut RawNs> {
        let s = self.d().strings;
        let u = s.uris().intern(uri)?;
        let p = match prefix {
            Some(p) => Some(s.prefixes().intern(p)?),
            None => None,
        };
        let raw = RawNs {
            next: ptr::null_mut(),
            r#type: EXI_NAMESPACE_DECL,
            href: u.as_cptr(),
            prefix: p.as_ref().map_or(ptr::null(), |h| h.as_cptr()),
            _private: ptr::null_mut(),
            context: self.doc_ptr(),
            uriId: u.id().index(),
            _pad: 0,
        };
        Ok(Box::into_raw(Box::new(NsBox { raw, uri: u, prefix: p }))
            as *mut RawNs)
    }

    /// The `xml` namespace's declaration, made on the document when
    /// first needed.
    pub(super) fn xml_ns(&mut self) -> Result<*mut RawNs> {
        let d = self.doc_ptr();
        // SAFETY: the document's own field.
        unsafe {
            if (*d).oldNs.is_null() {
                (*d).oldNs = self.new_ns(Some("xml"), XML_NS)?;
            }
            Ok((*d).oldNs)
        }
    }

    /// The declaration in scope at `el` for `prefix`, nearest first.
    pub(super) fn find_ns(
        &self,
        el: *mut RawNode,
        prefix: Option<&str>,
    ) -> Option<*mut RawNs> {
        let prefix = prefix.filter(|p| !p.is_empty());
        let mut e = el;
        // SAFETY: walking live ancestors and their declarations.
        unsafe {
            while !e.is_null() && (*e).r#type == EXI_ELEMENT_NODE {
                let ns = list((*e).nsDef).find(|&ns| ns_prefix(ns) == prefix);
                if ns.is_some() {
                    return ns;
                }
                e = (*e).parent;
            }
            if prefix == Some("xml") {
                return (!(*self.doc_ptr()).oldNs.is_null())
                    .then(|| (*self.doc_ptr()).oldNs);
            }
        }
        None
    }

    /// A declaration in scope at `el` for `uri` whose prefix is not
    /// redeclared nearer (`xmlSearchNsByHref`). With `prefixed`, the
    /// default namespace does not count.
    pub(super) fn find_ns_by_href(
        &self,
        el: *mut RawNode,
        uri: &str,
        prefixed: bool,
    ) -> Option<*mut RawNs> {
        let mut e = el;
        // SAFETY: as `find_ns`.
        unsafe {
            while !e.is_null() && (*e).r#type == EXI_ELEMENT_NODE {
                let ns = list((*e).nsDef).find(|&ns| {
                    str_at((*ns).href) == uri
                        && !(prefixed && (*ns).prefix.is_null())
                        && self.find_ns(el, ns_prefix(ns)) == Some(ns)
                });
                if ns.is_some() {
                    return ns;
                }
                e = (*e).parent;
            }
        }
        None
    }

    /// The URI `prefix` is bound to at `node` (`xmlSearchNs`); `None`
    /// for the default namespace when there is none. `xml` is always
    /// bound.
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
    /// doc.declare_ns(root, Some("p"), "urn:demo")?;
    /// assert_eq!(doc.search_ns(a, Some("p")), Some("urn:demo"));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn search_ns(
        &self,
        node: NodeId,
        prefix: Option<&str>,
    ) -> Option<&str> {
        if prefix == Some("xml") {
            return Some(XML_NS);
        }
        let el = self.scope_element(node)?;
        // SAFETY: a live declaration; its string lives as long as
        // `&self`.
        self.find_ns(el, prefix)
            .map(|ns| unsafe { str_at((*ns).href) })
            .filter(|u| !u.is_empty())
    }

    /// A prefix bound to `uri` at `node` (`xmlSearchNsByHref`):
    /// `Some(None)` for the default namespace, `None` when `uri` is not
    /// in scope.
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
    /// doc.declare_ns(root, Some("p"), "urn:demo")?;
    /// assert_eq!(doc.search_ns_by_href(a, "urn:demo"), Some(Some("p")));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn search_ns_by_href(
        &self,
        node: NodeId,
        uri: &str,
    ) -> Option<Option<&str>> {
        if uri == XML_NS {
            return Some(Some("xml"));
        }
        let el = self.scope_element(node)?;
        // SAFETY: as `search_ns`.
        self.find_ns_by_href(el, uri, false).map(|ns| unsafe { ns_prefix(ns) })
    }

    /// The namespaces declared on an element: `(prefix, uri)`, `None`
    /// for the default.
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
    /// doc.declare_ns(root, Some("p"), "urn:demo")?;
    /// assert_eq!(doc.namespaces(root), [(Some("p"), "urn:demo")]);
    /// assert!(doc.namespaces(a).is_empty());
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn namespaces(&self, element: NodeId) -> Vec<(Option<&str>, &str)> {
        let p = self.p(element);
        // SAFETY: a live element's declarations; their strings live as
        // long as `&self`.
        unsafe {
            if (*p).r#type != EXI_ELEMENT_NODE {
                return Vec::new();
            }
            list((*(p as *mut RawNode)).nsDef)
                .map(|ns| (ns_prefix(ns), str_at((*ns).href)))
                .collect()
        }
    }

    /// The element whose scope applies at `node`: itself, an
    /// attribute's element, or a leaf's parent.
    pub(super) fn scope_element(&self, node: NodeId) -> Option<*mut RawNode> {
        let mut p = self.p(node);
        // SAFETY: walking live nodes.
        unsafe {
            while !p.is_null() && (*p).r#type != EXI_ELEMENT_NODE {
                p = (*p).parent as *mut RawCommon;
            }
        }
        (!p.is_null()).then_some(p as *mut RawNode)
    }

    /// The document's URL (`doc->URL`), when it was read from one.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// assert_eq!(doc.url(), None);
    /// doc.set_url("urn:document");
    /// assert_eq!(doc.url(), Some("urn:document"));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn url(&self) -> Option<&str> {
        self.d().url.as_ref().map(|b| text_of(b))
    }

    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// doc.set_url("urn:document");
    /// assert_eq!(doc.url(), Some("urn:document"));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn set_url(&mut self, url: &str) {
        let b = cstr(url);
        let d = self.dm();
        d.raw.URL = b.as_ptr();
        d.url = Some(b);
    }

    /// The declaration `prefix` is bound to at `node`, as a C pointer;
    /// the `xml` namespace's is made on first use.
    #[cfg_attr(not(feature = "capi"), allow(dead_code))] // for the C API
    pub(crate) fn ns_raw(
        &mut self,
        node: NodeId,
        prefix: Option<&str>,
    ) -> *mut RawNs {
        if prefix == Some("xml") {
            return self.xml_ns().unwrap_or(ptr::null_mut());
        }
        match self.scope_element(node) {
            Some(el) => self.find_ns(el, prefix).unwrap_or(ptr::null_mut()),
            None => ptr::null_mut(),
        }
    }

    /// As [`ns_raw`](Self::ns_raw), by URI.
    #[cfg_attr(not(feature = "capi"), allow(dead_code))] // for the C API
    pub(crate) fn ns_raw_by_href(
        &mut self,
        node: NodeId,
        uri: &str,
    ) -> *mut RawNs {
        if uri == XML_NS {
            return self.xml_ns().unwrap_or(ptr::null_mut());
        }
        match self.scope_element(node) {
            Some(el) => {
                self.find_ns_by_href(el, uri, false).unwrap_or(ptr::null_mut())
            }
            None => ptr::null_mut(),
        }
    }

    /// Declares and returns the declaration, as a C pointer.
    #[cfg_attr(not(feature = "capi"), allow(dead_code))] // for the C API
    pub(crate) fn declare_ns_raw(
        &mut self,
        element: NodeId,
        prefix: Option<&str>,
        uri: &str,
    ) -> Result<*mut RawNs> {
        let el = self.p(element);
        // SAFETY: a live node.
        if unsafe { (*el).r#type } != EXI_ELEMENT_NODE {
            return Err(arg("namespaces are declared on elements"));
        }
        let ns = self.declare_raw(el as *mut RawNode, prefix, uri)?;
        let mode = self.mode_at(el);
        self.fix_ns_tree(el as *mut RawNode, mode)?;
        Ok(ns)
    }
}
