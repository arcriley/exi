// src/dom/slots.rs
//
// Space for nodes
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Slots and memory for new nodes, and the values put in them.

use super::*;

impl<'g> Document<'g> {
    #[cfg(feature = "xml")]
    pub(crate) fn reserve_nodes(&mut self, additional: usize) {
        let d = self.dm();
        d.ptrs.reserve(additional);
        d.gens.reserve(additional);
    }

    /// Reserves slots for the nodes of XML text. Each `<` begins a
    /// node and is usually followed by text; each `=` is an attribute
    /// and its text node. This slightly overestimates (1-10 % on the
    /// benchmark documents), so the table never grows;
    /// [`shrink_slots`](Self::shrink_slots) gives back the rest.
    #[cfg(feature = "xml")]
    pub(crate) fn reserve_for_xml(&mut self, xml: &[u8]) {
        use crate::xml::scan::count;
        self.reserve_nodes(2 * (count(xml, b'<') + count(xml, b'=')));
    }

    /// Gives back slot capacity a parse reserved but did not use, when
    /// that is more than an eighth.
    #[cfg(feature = "xml")]
    pub(crate) fn shrink_slots(&mut self) {
        let d = self.dm();
        if d.ptrs.capacity() - d.ptrs.len() > d.ptrs.len() / 8 {
            d.ptrs.shrink_to_fit();
            d.gens.shrink_to_fit();
        }
    }

    pub(super) fn reserve_slot(&mut self) -> u32 {
        let d = self.dm();
        match d.free.pop() {
            Some(i) => i,
            None => {
                d.ptrs.push(ptr::null_mut());
                d.gens.push(0);
                (d.ptrs.len() - 1) as u32
            }
        }
    }

    pub(super) fn alloc_node(
        &mut self,
        kind: core::ffi::c_int,
    ) -> *mut RawCommon {
        let slot = self.reserve_slot();
        let doc = self.doc_ptr();
        let d = self.dm();
        let p = if kind == EXI_ELEMENT_NODE {
            d.arena.alloc(ElemBox {
                raw: RawNode::blank(kind, doc),
                slot,
                want_prefix: NO_ID,
            })
        } else {
            d.arena.alloc(NodeBox {
                raw: RawNode::blank(kind, doc),
                x: Extra::new(slot),
            })
        };
        d.ptrs[slot as usize] = p;
        p
    }

    pub(super) fn alloc_attr(&mut self) -> *mut RawCommon {
        let slot = self.reserve_slot();
        let doc = self.doc_ptr();
        let d = self.dm();
        let p = d.arena.alloc(AttrBox {
            raw: RawAttr::blank(doc),
            slot,
            want_prefix: NO_ID,
        });
        d.ptrs[slot as usize] = p;
        p
    }

    /// Allocates an attribute and its child text node contiguously in
    /// the arena (used by `DocumentBuilder::attribute_ev`).
    pub(super) fn alloc_attr_and_text(
        &mut self,
    ) -> (*mut RawCommon, *mut RawCommon) {
        let a_slot = self.reserve_slot();
        let t_slot = self.reserve_slot();
        let doc = self.doc_ptr();
        let d = self.dm();
        let (ap, tp) = d.arena.alloc_attr_and_node(
            AttrBox {
                raw: RawAttr::blank(doc),
                slot: a_slot,
                want_prefix: NO_ID,
            },
            NodeBox {
                raw: RawNode::blank(EXI_TEXT_NODE, doc),
                x: Extra::new(t_slot),
            },
        );
        d.ptrs[a_slot as usize] = ap;
        d.ptrs[t_slot as usize] = tp;
        (ap, tp)
    }

    pub(super) fn alloc_dtd(
        &mut self,
        name: CBuf,
        ids: [CBuf; 3],
    ) -> *mut RawCommon {
        let slot = self.reserve_slot();
        let b = Box::new(DtdBox {
            raw: RawDtd::blank(self.doc_ptr()),
            slot,
            name,
            ids,
        });
        let p = Box::into_raw(b) as *mut RawCommon;
        let d = self.dm();
        d.ptrs[slot as usize] = p;
        d.heap_nodes.push(slot);
        p
    }

    pub(super) fn alloc_text_raw(&mut self, text: &str) -> *mut RawCommon {
        let p = self.alloc_node(EXI_TEXT_NODE);
        self.set_text(p, text);
        p
    }

    pub(super) fn alloc_value_raw(
        &mut self,
        value: OwnedValue,
    ) -> *mut RawCommon {
        let p = self.alloc_node(EXI_TEXT_NODE);
        self.set_typed(p, value);
        p
    }

    pub(super) fn alloc_value_ref_raw(
        &mut self,
        value: &Value<'_>,
    ) -> *mut RawCommon {
        let p = self.alloc_node(EXI_TEXT_NODE);
        self.set_value(p, value);
        p
    }

    /// Sets the text of a text, comment or PI node.
    pub(super) fn set_text(&mut self, p: *mut RawCommon, s: &str) {
        // SAFETY: `p` is a live `NodeBox` of this document with a
        // `content` field. Its payload owns the NUL-terminated bytes
        // (inline or heap-allocated), and the arena address never moves
        // while live.
        unsafe {
            if (*p).r#type == EXI_PI_NODE {
                let data = cstr(s);
                (*(p as *mut RawNode)).content = data.as_ptr() as *mut u8;
                if let Payload::Pi(pair) = &mut extra_mut(p).payload {
                    pair.1 = data;
                }
                return;
            }
            if s.len() <= INLINE_MAX {
                let mut buf = [0u8; INLINE_MAX + 1];
                buf[..s.len()].copy_from_slice(s.as_bytes());
                let x = extra_mut(p);
                x.payload = Payload::Inline { len: s.len() as u8, buf };
                let ptr = match &mut x.payload {
                    Payload::Inline { buf, .. } => buf.as_mut_ptr(),
                    _ => unreachable!(),
                };
                (*(p as *mut RawNode)).content = ptr;
            } else if s.len() <= arena::TEXT_MAX {
                let ptr = self.dm().arena.alloc_text(s.as_bytes());
                (*(p as *mut RawNode)).content = ptr;
                extra_mut(p).payload =
                    Payload::Arena { ptr, len: s.len() as u32 };
            } else {
                let text = cstr(s);
                (*(p as *mut RawNode)).content = text.as_ptr() as *mut u8;
                let x = extra_mut(p);
                let slot = x.slot;
                x.payload = Payload::Text(text);
                self.dm().heap_nodes.push(slot);
            }
        }
    }

    pub(super) fn set_typed(&mut self, p: *mut RawCommon, v: OwnedValue) {
        match Payload::scalar(&v.as_value()) {
            Some(x) => self.set_scalar(p, x),
            None => match v {
                OwnedValue::Str(s) => self.set_text(p, &s),
                v => self.set_boxed(p, v),
            },
        }
    }

    pub(super) fn set_value(&mut self, p: *mut RawCommon, v: &Value<'_>) {
        match v {
            Value::Str(s) => self.set_text(p, s),
            v => match Payload::scalar(v) {
                Some(x) => self.set_scalar(p, x),
                None => self.set_boxed(p, v.to_owned()),
            },
        }
    }

    /// Sets a value kept inline in the node.
    fn set_scalar(&mut self, p: *mut RawCommon, x: Payload) {
        // SAFETY: as in `set_text`.
        unsafe {
            (*(p as *mut RawNode)).content = ptr::null_mut();
            extra_mut(p).payload = x;
        }
    }

    /// Sets a value kept in a heap box.
    fn set_boxed(&mut self, p: *mut RawCommon, v: OwnedValue) {
        // SAFETY: as in `set_text`.
        let slot = unsafe {
            (*(p as *mut RawNode)).content = ptr::null_mut();
            let x = extra_mut(p);
            x.payload = Payload::Typed(Box::new(v));
            x.slot
        };
        self.dm().heap_nodes.push(slot);
    }
}
