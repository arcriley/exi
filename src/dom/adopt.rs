// src/dom/adopt.rs
//
// Nodes moved between documents
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Moving a node and everything inside it to another document.

use super::*;

impl<'g> Document<'g> {
    /// Moves `n` and everything inside it from another document into
    /// this one, unlinked (libxml2's `xmlDOMWrapAdoptNode`;
    /// `xmlAddChild` does it for nodes of another document). Ids in
    /// `from` for the moved nodes are no longer valid; the nodes' C
    /// pointers stay the same. With different string tables the names
    /// are interned again. An interning error leaves the source tree
    /// intact.
    ///
    /// ```
    /// # #[cfg(feature = "xml")] {
    /// # use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut a = Document::parse_xml(&strings, b"<a><moved x='1'>t</moved></a>")?;
    /// let mut b = Document::parse_xml(&strings, b"<b/>")?;
    /// let m = a.first_child(a.root().unwrap()).unwrap();
    /// let ptr = a.raw(m);
    /// let m = b.adopt(&mut a, m)?;
    /// assert_eq!(b.raw(m), ptr);                 // the same node, now b's
    /// b.append_child(b.root().unwrap(), m)?;
    /// assert_eq!(b.to_xml()?, r#"<b><moved x="1">t</moved></b>"#);
    /// assert_eq!(a.to_xml()?, "<a/>");
    /// # }
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn adopt(
        &mut self,
        from: &mut Document<'_>,
        n: NodeId,
    ) -> Result<NodeId> {
        if n.index == 0 {
            return Err(arg("a document node cannot be adopted"));
        }
        let p = from.p(n);
        if ptr::eq(self.doc_ptr(), from.doc_ptr()) {
            return Ok(n);
        }
        let strings = self.d().strings;
        let from_strings = from.d().strings;
        let same = ptr::eq(strings, from_strings);
        let from_doc = from.doc_ptr();
        let mut todo = alloc::vec![p];
        let mut nodes = Vec::new();
        let mut namespaces = Vec::new();
        let mut uses_xml = false;
        let mut has_default_ns = false;
        // SAFETY: all pointers are in the source tree. Stage fallible
        // operations while the source still owns every node.
        unsafe {
            while let Some(node) = todo.pop() {
                let kind = (*node).r#type;
                let ns_field = ns_field(node);
                let implicit_xml = !ns_field.is_null()
                    && !(*ns_field).is_null()
                    && *ns_field == (*from_doc).oldNs;
                uses_xml |= implicit_xml;
                let name = if !same && !ns_field.is_null() {
                    let (u, l) = raw_ids(node);
                    let uri = strings
                        .uris()
                        .intern(name_str::<Uri>(from_strings, u))?;
                    let local = strings
                        .locals()
                        .intern(name_str::<Local>(from_strings, l))?;
                    let w = want_prefix_id(node);
                    let want = if w != NO_ID {
                        let pre = from_strings
                            .prefixes()
                            .resolve(StrId::from_raw(w));
                        Some(strings.prefixes().intern(pre)?)
                    } else {
                        None
                    };
                    Some((uri, local, want))
                } else {
                    None
                };
                nodes.push((node, name, implicit_xml.then_some(ns_field)));
                todo.extend(list((*node).children).map(|c| c.cast()));
                if kind == EXI_ELEMENT_NODE {
                    let el = node.cast::<RawNode>();
                    todo.extend(list((*el).properties).map(|a| a.cast()));
                    for ns in list((*el).nsDef) {
                        if (*ns).prefix.is_null()
                            && !str_at((*ns).href).is_empty()
                        {
                            has_default_ns = true;
                        }
                        let names = if same {
                            None
                        } else {
                            let b = &*ns.cast::<NsBox<'_>>();
                            let uri = strings.uris().intern(b.uri.as_str())?;
                            let prefix = b
                                .prefix
                                .as_ref()
                                .map(|h| strings.prefixes().intern(h.as_str()))
                                .transpose()?;
                            Some((uri, prefix))
                        };
                        namespaces.push((ns, names));
                    }
                }
            }
            let xml = if uses_xml { self.xml_ns()? } else { ptr::null_mut() };
            from.unlink(n);
            if (*p).r#type == EXI_DTD_NODE && (*from_doc).intSubset == p.cast()
            {
                (*from_doc).intSubset = ptr::null_mut();
            }
            if has_default_ns {
                self.dm().has_default_ns = true;
            }
            for (node, name, xml_field) in nodes {
                let kind = (*node).r#type;
                from.dm().release_slot(node_slot(node));
                let mine = self.reserve_slot();
                if kind != EXI_DTD_NODE {
                    NodeArena::transfer_node(
                        &mut from.dm().arena,
                        &mut self.dm().arena,
                        node,
                    );
                }
                self.dm().ptrs[mine as usize] = node;
                set_node_slot(node, mine);
                (*node).doc = self.doc_ptr();
                // Text in the source's text arena is freed with the
                // source: the node takes a copy of its own.
                if !matches!(
                    kind,
                    EXI_DTD_NODE | EXI_ELEMENT_NODE | EXI_ATTRIBUTE_NODE
                ) {
                    let x = extra_mut(node);
                    if let Payload::Arena { .. } = x.payload {
                        let text = cstr(x.text());
                        (*(node as *mut RawNode)).content =
                            text.as_ptr() as *mut u8;
                        x.payload = Payload::Text(text);
                    }
                }
                let needs_heap = match kind {
                    EXI_DTD_NODE => true,
                    EXI_ELEMENT_NODE => {
                        !(*(node as *const RawNode)).nsDef.is_null()
                    }
                    EXI_ATTRIBUTE_NODE => false,
                    _ => extra(node).has_heap_payload(),
                };
                if needs_heap {
                    self.dm().heap_nodes.push(mine);
                }
                if let Some((uri, local, want)) = name {
                    let (uid, lid) = (self.keep(uri), self.keep(local));
                    Self::install_name_ids(node, strings, uid, lid);
                    let want = want.map(|h| self.keep(h).index());
                    set_want_prefix_id(node, want.unwrap_or(NO_ID));
                } else if matches!(kind, EXI_ELEMENT_NODE | EXI_ATTRIBUTE_NODE)
                {
                    let (u, l) = raw_ids(node);
                    if u != NO_ID {
                        self.hold::<Uri>(StrId::from_raw(u));
                    }
                    if l != NO_ID {
                        self.hold::<Local>(StrId::from_raw(l));
                    }
                    let w = want_prefix_id(node);
                    if w != NO_ID {
                        self.hold::<Prefix>(StrId::from_raw(w));
                    }
                }
                if let Some(field) = xml_field {
                    *field = xml;
                }
            }
            for (ns, names) in namespaces {
                let b = &mut *ns.cast::<NsBox<'g>>();
                b.raw.context = self.doc_ptr();
                if let Some((uri, prefix)) = names {
                    b.raw.href = uri.as_cptr();
                    b.raw.uriId = uri.id().index();
                    b.raw.prefix =
                        prefix.as_ref().map_or(ptr::null(), |h| h.as_cptr());
                    b.uri = uri;
                    b.prefix = prefix;
                }
            }
        }
        Ok(self.id(p))
    }
}
