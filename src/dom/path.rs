// src/dom/path.rs
//
// Paths to nodes
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! A path that names one node (`xmlGetNodePath`).

use super::*;

impl<'g> Document<'g> {
    /// A path to `n` (`xmlGetNodePath`): `/feed/entry[2]/title`,
    /// `/feed/@id`, `/feed/text()[1]`. Names have their prefixes;
    /// elements in a default namespace are written `*[local-name()='x'
    /// ]`… as libxml2 writes `*`.
    ///
    /// ```
    /// # #[cfg(feature = "xml")] {
    /// # use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let doc = Document::parse_xml(&strings, br#"<a><b/><b x="1">t</b></a>"#)?;
    /// let b2 = doc.last_element_child(doc.root().unwrap()).unwrap();
    /// assert_eq!(doc.path(b2), "/a/b[2]");
    /// assert_eq!(doc.path(doc.attribute_node(b2, "x").unwrap()), "/a/b[2]/@x");
    /// assert_eq!(doc.path(doc.first_child(b2).unwrap()), "/a/b[2]/text()");
    /// # }
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn path(&self, n: NodeId) -> String {
        let mut parts: Vec<String> = Vec::new();
        let mut cur = Some(n);
        while let Some(c) = cur {
            let step = match self.kind(c) {
                NodeKind::Document => break,
                NodeKind::Attribute => alloc::format!("@{}", self.qname(c)),
                NodeKind::Element => {
                    let q = self.qname(c);
                    let me = self.global_name(c);
                    // `*` (an element in a default namespace) counts
                    // every element in that namespace, as libxml2 does.
                    let uri = me.map(|g| g.uri);
                    let generic = q == "*";
                    let same = |x: NodeId| {
                        self.kind(x) == NodeKind::Element
                            && if generic {
                                self.global_name(x).map(|g| g.uri) == uri
                                    && self.qname(x) == "*"
                            } else {
                                self.global_name(x) == me
                            }
                    };
                    alloc::format!("{q}{}", self.position(c, same))
                }
                NodeKind::Text => alloc::format!(
                    "text(){}",
                    self.position(c, |x| self.kind(x) == NodeKind::Text)
                ),
                NodeKind::Comment => alloc::format!(
                    "comment(){}",
                    self.position(c, |x| self.kind(x) == NodeKind::Comment)
                ),
                NodeKind::ProcessingInstruction => alloc::format!(
                    "processing-instruction('{}')",
                    self.node_name(c)
                ),
                NodeKind::EntityReference | NodeKind::Doctype => {
                    "node()".into()
                }
            };
            parts.push(step);
            cur = self.parent(c);
        }
        parts.reverse();
        alloc::format!("/{}", parts.join("/"))
    }

    pub(super) fn qname(&self, n: NodeId) -> String {
        match self.name(n) {
            Some(nm) => match nm.prefix() {
                Some(p) if !p.is_empty() => {
                    alloc::format!("{p}:{}", nm.local_name())
                }
                _ if !nm.uri().is_empty()
                    && self.kind(n) == NodeKind::Element =>
                {
                    "*".into()
                }
                _ => nm.local_name().into(),
            },
            None => String::new(),
        }
    }

    /// `[k]` when siblings like `n` (by `same`) are more than one.
    pub(super) fn position(
        &self,
        n: NodeId,
        same: impl Fn(NodeId) -> bool,
    ) -> String {
        let Some(p) = self.parent(n) else { return String::new() };
        let mut k = 0;
        let mut mine = 0;
        for c in self.children(p) {
            if same(c) {
                k += 1;
                if c == n {
                    mine = k;
                }
            }
        }
        if k > 1 { alloc::format!("[{mine}]") } else { String::new() }
    }
}
