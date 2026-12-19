// src/dom/names.rs
//
// Names of nodes
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Names of elements and attributes, and the prefix each one wants.

use super::*;

impl<'g> Document<'g> {
    /// Sets the node's name from `name`, holding its strings on the
    /// document.
    pub(super) fn set_name(
        &mut self,
        p: *mut RawCommon,
        name: Name<'_>,
    ) -> Result<()> {
        let uri = self.intern::<Uri>(name.uri())?;
        let local = self.intern::<Local>(name.local_name())?;
        let s = self.d().strings;
        // SAFETY: the caller supplies a live element or attribute.
        unsafe { Self::install_name_ids(p, s, uri, local) };
        Ok(())
    }

    /// Sets the node's name from global ids already verified to belong
    /// to `self.strings()`, retaining each distinct id at most once per
    /// document.
    pub(super) fn set_name_global(
        &mut self,
        p: *mut RawCommon,
        g: GlobalName,
    ) {
        self.hold(g.uri);
        self.hold(g.local);
        let s = self.d().strings;
        // SAFETY: `g` belongs to `s` and is held by `self`.
        unsafe { Self::install_name_ids(p, s, g.uri, g.local) };
    }

    /// Installs the name ids of a live element or attribute.
    pub(super) unsafe fn install_name_ids(
        p: *mut RawCommon,
        strings: &GlobalStrings,
        uri: StrId<Uri>,
        local: StrId<Local>,
    ) {
        // SAFETY: `p` is a live element or attribute. The name pointer
        // points into `strings`, alive while the document holds
        // `local`.
        unsafe {
            match (*p).r#type {
                EXI_ATTRIBUTE_NODE => {
                    let a = p as *mut RawAttr;
                    (*a).uriId = uri.index();
                    (*a).localId = local.index();
                }
                _ => {
                    let n = p as *mut RawNode;
                    (*n).uriId = uri.index();
                    (*n).localId = local.index();
                }
            }
            (*p).name = strings.locals().resolve_cstr(local);
        }
    }

    /// Remembers the prefix wanted for an element's or attribute's
    /// namespace, used when its declaration is chosen.
    pub(super) fn want_prefix(
        &mut self,
        p: *mut RawCommon,
        prefix: Option<&str>,
    ) -> Result<()> {
        let id = match prefix.filter(|p| !p.is_empty()) {
            Some(pre) => Some(self.intern(pre)?),
            None => None,
        };
        self.want_prefix_id(p, id);
        Ok(())
    }

    /// As [`want_prefix`](Self::want_prefix), from an id in
    /// `self.strings()`, so it cannot fail.
    pub(super) fn want_prefix_id(
        &mut self,
        p: *mut RawCommon,
        id: Option<StrId<Prefix>>,
    ) {
        let new_id = match id {
            Some(id) => {
                self.hold(id);
                id.index()
            }
            None => NO_ID,
        };
        // SAFETY: a live element or attribute.
        unsafe { set_want_prefix_id(p, new_id) };
    }

    pub(super) fn want_prefix_str(
        &self,
        p: *mut RawCommon,
    ) -> Option<&'g str> {
        // SAFETY: a live element or attribute.
        let id = unsafe { want_prefix_id(p) };
        (id != NO_ID)
            .then(|| self.d().strings.prefixes().resolve(StrId::from_raw(id)))
    }

    /// Gives an element or attribute a new name, or a PI a new target
    /// (`xmlNodeSetName`, and with a namespace `xmlSetNs`).
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let mut doc = Document::new(&strings);
    /// let root = doc.new_element("root")?;
    /// doc.set_root(root)?;
    /// doc.rename(root, "settings")?;
    /// assert_eq!(doc.node_name(root), "settings");
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn rename(&mut self, n: NodeId, name: impl AsName) -> Result<()> {
        let name = name.as_name();
        let p = self.p(n);
        // SAFETY: a live node.
        match unsafe { (*p).r#type } {
            EXI_ELEMENT_NODE => {
                self.set_name(p, name)?;
                self.want_prefix(p, name.prefix())?;
                let mode = self.mode_at(p);
                self.fix_ns_tree(p as *mut RawNode, mode)
            }
            EXI_ATTRIBUTE_NODE => {
                check_attribute_name(name)?;
                self.set_name(p, name)?;
                self.want_prefix(p, name.prefix())?;
                let mode = self.mode_at(p);
                self.fix_attr_ns(p as *mut RawAttr, mode)
            }
            EXI_PI_NODE => {
                let b = cstr(name.local_name());
                // SAFETY: a live PI; `Payload::Pi` keeps both target
                // and data.
                unsafe {
                    (*p).name = b.as_ptr();
                    match &mut extra_mut(p).payload {
                        Payload::Pi(pair) => pair.0 = b,
                        slot => {
                            let data = cstr("");
                            (*(p as *mut RawNode)).content =
                                data.as_ptr() as *mut u8;
                            *slot = Payload::Pi(Box::new((b, data)));
                        }
                    }
                }
                Ok(())
            }
            _ => Err(arg(
                "only elements, attributes and PIs have names to change",
            )),
        }
    }
}
