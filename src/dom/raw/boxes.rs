// src/dom/raw/boxes.rs
//
// What Rust keeps with each node
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! The memory behind each C struct: the struct first, then what
//! Rust keeps with it.

use super::*;

/// What Rust keeps beside each text, comment, PI or entity-ref node:
/// its slot and owned payload.
pub(crate) struct Extra {
    /// The node's slot in the document's table.
    pub slot: u32,
    pub payload: Payload,
}

/// Inline short text, inline scalar typed values, a heap text buffer,
/// a boxed compound typed value, an entity-ref name, or a PI `(target,
/// data)` pair.
pub(crate) enum Payload {
    None,
    /// Short NUL-terminated UTF-8 text stored inline in the node box
    /// (`len as usize <= INLINE_MAX`, `buf[len as usize] == 0`).
    Inline {
        len: u8,
        buf: [u8; INLINE_MAX + 1],
    },
    /// NUL-terminated UTF-8 text in the document's text arena
    /// (`ptr[len] == 0`), owned by the arena, not the node.
    Arena {
        ptr: *const u8,
        len: u32,
    },
    Text(CBuf),
    Bool(bool),
    BoolDigit(bool),
    Int(i64),
    Float(Float),
    Decimal {
        negative: bool,
        fraction_digits: u8,
        integral: u64,
        fraction: u64,
    },
    /// Compound or oversized typed EXI value.
    Typed(Box<OwnedValue>),
    /// Backing buffer for an entity-ref name (keeps `RawNode::name`
    /// alive).
    Name(#[allow(dead_code)] CBuf),
    /// Processing instruction `(target, data)`, both NUL-terminated.
    Pi(Box<PiText>),
}

impl Payload {
    /// The inline form of a value that needs no heap memory; `None`
    /// for the others, strings included.
    pub fn scalar(v: &Value<'_>) -> Option<Payload> {
        Some(match *v {
            Value::Bool(b) => Payload::Bool(b),
            Value::BoolDigit(b) => Payload::BoolDigit(b),
            Value::Int(i) => Payload::Int(i),
            Value::Float(f) => Payload::Float(f),
            Value::Decimal(d) => Payload::Decimal {
                negative: d.negative,
                fraction_digits: d.fraction_digits,
                integral: d.integral,
                fraction: d.fraction,
            },
            _ => return None,
        })
    }
}

/// A processing instruction's target and data.
pub(crate) type PiText = (CBuf, CBuf);

impl Extra {
    pub fn new(slot: u32) -> Self {
        Extra { slot, payload: Payload::None }
    }

    pub fn text(&self) -> &str {
        match &self.payload {
            Payload::Inline { len, buf } => {
                // SAFETY: written from a `&str` in `set_text`.
                unsafe {
                    core::str::from_utf8_unchecked(&buf[..*len as usize])
                }
            }
            Payload::Arena { ptr, len } => {
                // SAFETY: written from a `&str` in `set_text`; the
                // arena outlives every node that points into it.
                unsafe {
                    core::str::from_utf8_unchecked(
                        core::slice::from_raw_parts(*ptr, *len as usize),
                    )
                }
            }
            Payload::Text(text) => text_of(text),
            Payload::Pi(pair) => text_of(&pair.1),
            _ => "",
        }
    }

    /// The node's value (for text/CDATA nodes): inline scalar values
    /// and text borrow directly without allocating.
    pub fn as_value(&self) -> Value<'_> {
        match &self.payload {
            Payload::Bool(b) => Value::Bool(*b),
            Payload::BoolDigit(b) => Value::BoolDigit(*b),
            Payload::Int(i) => Value::Int(*i),
            Payload::Float(f) => Value::Float(*f),
            Payload::Decimal {
                negative,
                fraction_digits,
                integral,
                fraction,
            } => Value::Decimal(Decimal {
                negative: *negative,
                integral: *integral,
                fraction: *fraction,
                fraction_digits: *fraction_digits,
            }),
            Payload::Typed(v) => v.as_value(),
            _ => Value::Str(self.text()),
        }
    }

    /// True when the payload owns a separate heap allocation that must
    /// be dropped before freeing the arena chunk.
    pub fn has_heap_payload(&self) -> bool {
        matches!(
            self.payload,
            Payload::Text(_)
                | Payload::Typed(_)
                | Payload::Name(_)
                | Payload::Pi(_)
        )
    }
}

/// Element box: `RawNode` plus slot and optional wanted `PrefixId`
/// (`NO_ID` when none). Names are held as reference-counted ids in
/// `raw.uriId` and `raw.localId`.
///
/// `align(8)`: the arena bumps by `size_of`, so every box must be a
/// multiple of 8 bytes. On 64-bit targets this changes nothing; on
/// 32-bit targets (ESP32-C6, RISC-V) it pads the box to 8.
#[repr(C, align(8))]
pub(crate) struct ElemBox {
    pub raw: RawNode,
    pub slot: u32,
    pub want_prefix: u32,
}

/// Node box: `RawNode` plus its payload.
///
/// `align(8)`: the arena bumps by `size_of`, so every box must be a
/// multiple of 8 bytes. On 64-bit targets this changes nothing; on
/// 32-bit targets (ESP32-C6, RISC-V) it pads the box to 8.
#[repr(C, align(8))]
pub(crate) struct NodeBox {
    pub raw: RawNode,
    pub x: Extra,
}

/// Attribute box: `RawAttr` plus slot and optional wanted `PrefixId`.
///
/// `align(8)`: the arena bumps by `size_of`, so every box must be a
/// multiple of 8 bytes. On 64-bit targets this changes nothing; on
/// 32-bit targets (ESP32-C6, RISC-V) it pads the box to 8.
#[repr(C, align(8))]
pub(crate) struct AttrBox {
    pub raw: RawAttr,
    pub slot: u32,
    pub want_prefix: u32,
}

#[repr(C)]
pub(crate) struct DtdBox {
    pub raw: RawDtd,
    pub slot: u32,
    pub name: CBuf,
    /// Public ID, system ID and internal subset, NUL-terminated.
    pub ids: [CBuf; 3],
}

#[repr(C)]
pub(crate) struct NsBox<'g> {
    pub raw: RawNs,
    pub uri: Held<'g, Uri>,
    pub prefix: Option<Held<'g, Prefix>>,
}

/// Where a node keeps its slot number.
///
/// # Safety
///
/// `p` is a live node of a document, not the document itself.
unsafe fn slot_field(p: *mut RawCommon) -> *mut u32 {
    // SAFETY: each box is repr(C) with its public C struct first.
    unsafe {
        match (*p).r#type {
            EXI_ELEMENT_NODE => &raw mut (*(p as *mut ElemBox)).slot,
            EXI_ATTRIBUTE_NODE => &raw mut (*(p as *mut AttrBox)).slot,
            EXI_DTD_NODE => &raw mut (*(p as *mut DtdBox)).slot,
            _ => &raw mut (*(p as *mut NodeBox)).x.slot,
        }
    }
}

/// The slot number of any non-document node.
///
/// # Safety
///
/// `p` is a live node of a document, not the document itself.
pub(crate) unsafe fn node_slot(p: *mut RawCommon) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { *slot_field(p) }
}

/// Sets the slot number of any non-document node.
///
/// # Safety
///
/// As [`node_slot`], with exclusive access to the node.
pub(crate) unsafe fn set_node_slot(p: *mut RawCommon, slot: u32) {
    // SAFETY: the caller's contract.
    unsafe { *slot_field(p) = slot }
}

/// Where an element or attribute keeps its wanted prefix id; null for
/// other nodes.
///
/// # Safety
///
/// `p` is a live node.
unsafe fn want_field(p: *mut RawCommon) -> *mut u32 {
    // SAFETY: each box is repr(C) with its public C struct first.
    unsafe {
        match (*p).r#type {
            EXI_ELEMENT_NODE => &raw mut (*(p as *mut ElemBox)).want_prefix,
            EXI_ATTRIBUTE_NODE => &raw mut (*(p as *mut AttrBox)).want_prefix,
            _ => ptr::null_mut(),
        }
    }
}

/// The wanted prefix id (`NO_ID` when none) of an element or attribute.
///
/// # Safety
///
/// `p` is a live node.
pub(crate) unsafe fn want_prefix_id(p: *mut RawCommon) -> u32 {
    // SAFETY: the caller's contract; null is not read.
    unsafe { want_field(p).as_ref().copied().unwrap_or(NO_ID) }
}

/// Sets the wanted prefix id of an element or attribute (`NO_ID` for
/// none).
///
/// # Safety
///
/// `p` is a live node, exclusively borrowed.
pub(crate) unsafe fn set_want_prefix_id(p: *mut RawCommon, id: u32) {
    // SAFETY: the caller's contract; null is not written.
    if let Some(want) = unsafe { want_field(p).as_mut() } {
        *want = id;
    }
}

/// The Rust side of a text, comment, PI or entity-ref node (`NodeBox`).
///
/// # Safety
///
/// `p` is a live `NodeBox` (not a document, element, attribute or DTD).
pub(crate) unsafe fn extra<'a>(p: *mut RawCommon) -> &'a Extra {
    // SAFETY: the caller keeps the node alive for the borrow.
    unsafe { &(*(p as *const NodeBox)).x }
}

/// Mutable metadata of a `NodeBox`.
///
/// # Safety
///
/// As [`extra`], with exclusive access to the metadata for the borrow.
pub(crate) unsafe fn extra_mut<'a>(p: *mut RawCommon) -> &'a mut Extra {
    // SAFETY: the caller keeps the node alive and exclusively borrowed.
    unsafe { &mut (*(p as *mut NodeBox)).x }
}

/// Drops any external heap allocation owned by `p` (idempotent:
/// replaces `Payload` with `Payload::None`, frees `DtdBox` for DTDs).
/// Does not free `p`'s arena slot or release document-retained string
/// ids.
///
/// # Safety
///
/// `p` is a live node owned by the dropping document (for
/// `EXI_DTD_NODE`, `p` is never used again after this call).
pub(crate) unsafe fn drop_node_payload(p: *mut RawCommon) {
    // SAFETY: each box is `repr(C)` matching `(*p).r#type`.
    unsafe {
        match (*p).r#type {
            EXI_ELEMENT_NODE | EXI_ATTRIBUTE_NODE => {}
            EXI_DTD_NODE => drop(Box::from_raw(p as *mut DtdBox)),
            _ => {
                extra_mut(p).payload = Payload::None;
            }
        }
    }
}
