// src/dom/raw.rs
//
// C-compatible document tree layout
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! These are the structs C programs see (`include/exi_dom.h`):
//! libxml2's `xmlDoc`, `xmlNode`, `xmlAttr`, `xmlNs` and `xmlDtd`, with
//! the same fields in the same order, so tree walks written for libxml2
//! (`for (cur = node->children; cur; cur = cur->next)`) work unchanged.
//! Each struct then has fields libxml2 does not: the name's global ids
//! (`uriId`, `localId`), for comparing names as integers.
//!
//! The first nine fields of `exiDoc`, `exiNode`, `exiAttr` and `exiDtd`
//! are the same ([`RawCommon`]), so a pointer to any of them can be
//! read as a `RawCommon`, as libxml2 code does with `xmlNodePtr`.
//!
//! Rust code uses [`Document`](super::Document) and [`NodeId`](super::NodeId) instead.
//! The structs are public for the C ABI and for programs that walk a
//! tree the same way: reading them is safe while the document is
//! borrowed; writing them is not supported.

#![allow(non_snake_case)]

mod boxes;
mod text;

use alloc::boxed::Box;
use core::ffi::{c_int, c_void};
use core::ptr;

use crate::strings::{Held, Prefix, Uri};
use crate::{Decimal, Float, OwnedValue, Value};

pub(crate) use boxes::{
    AttrBox, DtdBox, ElemBox, Extra, NodeBox, NsBox, Payload,
    drop_node_payload, extra, extra_mut, node_slot, set_node_slot,
    set_want_prefix_id, want_prefix_id,
};
pub(crate) use text::{CBuf, cstr, str_at, text_of};

/// `xmlElementType`: the `type` field. The numbers are libxml2's.
pub type ExiElementType = c_int;
pub const EXI_ELEMENT_NODE: c_int = 1;
pub const EXI_ATTRIBUTE_NODE: c_int = 2;
pub const EXI_TEXT_NODE: c_int = 3;
pub const EXI_CDATA_SECTION_NODE: c_int = 4;
pub const EXI_ENTITY_REF_NODE: c_int = 5;
pub const EXI_PI_NODE: c_int = 7;
pub const EXI_COMMENT_NODE: c_int = 8;
pub const EXI_DOCUMENT_NODE: c_int = 9;
pub const EXI_DTD_NODE: c_int = 14;
pub const EXI_NAMESPACE_DECL: c_int = 18;

/// The fields every tree struct starts with.
#[repr(C)]
#[derive(Debug)]
pub struct RawCommon {
    pub _private: *mut c_void,
    pub r#type: ExiElementType,
    pub name: *const u8,
    pub children: *mut RawNode,
    pub last: *mut RawNode,
    pub parent: *mut RawNode,
    pub next: *mut RawNode,
    pub prev: *mut RawNode,
    pub doc: *mut RawDoc,
}

/// `exiNode` (libxml2 `xmlNode`): elements, text, comments, PIs, entity
/// references.
#[repr(C)]
#[derive(Debug)]
pub struct RawNode {
    pub _private: *mut c_void,
    pub r#type: ExiElementType,
    /// Elements: the local name. Text: `"text"`. Comments: `"comment"`.
    /// PIs: the target.
    pub name: *const u8,
    pub children: *mut RawNode,
    pub last: *mut RawNode,
    pub parent: *mut RawNode,
    pub next: *mut RawNode,
    pub prev: *mut RawNode,
    pub doc: *mut RawDoc,
    /// The element's namespace declaration, NULL for no namespace.
    pub ns: *mut RawNs,
    /// Text, comment and PI data, NUL-terminated. NULL for a typed
    /// value: read it with `exiNodeGetContent` or `exiNodeGetValue`.
    pub content: *mut u8,
    pub properties: *mut RawAttr,
    /// Namespaces declared on this element.
    pub nsDef: *mut RawNs,
    pub psvi: *mut c_void,
    /// The line of the start tag in XML text, at most 65535; 0 when
    /// unknown.
    pub line: u16,
    pub extra: u16,
    /// The name's ids in the document's global string tables;
    /// `u32::MAX` when it has none.
    pub uriId: u32,
    pub localId: u32,
}

/// `exiAttr` (libxml2 `xmlAttr`). The value is the text node(s) in
/// `children`.
#[repr(C)]
#[derive(Debug)]
pub struct RawAttr {
    pub _private: *mut c_void,
    pub r#type: ExiElementType,
    pub name: *const u8,
    pub children: *mut RawNode,
    pub last: *mut RawNode,
    pub parent: *mut RawNode,
    pub next: *mut RawAttr,
    pub prev: *mut RawAttr,
    pub doc: *mut RawDoc,
    pub ns: *mut RawNs,
    pub atype: c_int,
    pub psvi: *mut c_void,
    pub id: *mut c_void,
    pub uriId: u32,
    pub localId: u32,
}

/// `exiNs` (libxml2 `xmlNs`): one namespace declaration.
#[repr(C)]
#[derive(Debug)]
pub struct RawNs {
    pub next: *mut RawNs,
    pub r#type: ExiElementType,
    pub href: *const u8,
    /// NULL for the default namespace.
    pub prefix: *const u8,
    pub _private: *mut c_void,
    pub context: *mut RawDoc,
    pub uriId: u32,
    pub _pad: u32,
}

/// `exiDtd` (libxml2 `xmlDtd`): the document type declaration.
/// Declarations inside it are not parsed; `exiDtdInternalSubset` gives
/// the text.
#[repr(C)]
#[derive(Debug)]
pub struct RawDtd {
    pub _private: *mut c_void,
    pub r#type: ExiElementType,
    pub name: *const u8,
    pub children: *mut RawNode,
    pub last: *mut RawNode,
    pub parent: *mut RawDoc,
    pub next: *mut RawNode,
    pub prev: *mut RawNode,
    pub doc: *mut RawDoc,
    pub notations: *mut c_void,
    pub elements: *mut c_void,
    pub attributes: *mut c_void,
    pub entities: *mut c_void,
    pub ExternalID: *const u8,
    pub SystemID: *const u8,
    pub pentities: *mut c_void,
}

/// `exiDoc` (libxml2 `xmlDoc`).
#[repr(C)]
#[derive(Debug)]
pub struct RawDoc {
    pub _private: *mut c_void,
    pub r#type: ExiElementType,
    pub name: *mut u8,
    pub children: *mut RawNode,
    pub last: *mut RawNode,
    pub parent: *mut RawNode,
    pub next: *mut RawNode,
    pub prev: *mut RawNode,
    pub doc: *mut RawDoc,
    pub compression: c_int,
    pub standalone: c_int,
    pub intSubset: *mut RawDtd,
    pub extSubset: *mut RawDtd,
    /// The `xml` namespace, when an `xml:` attribute needed it.
    pub oldNs: *mut RawNs,
    pub version: *const u8,
    pub encoding: *const u8,
    pub ids: *mut c_void,
    pub refs: *mut c_void,
    pub URL: *const u8,
    pub charset: c_int,
    pub dict: *mut c_void,
    pub psvi: *mut c_void,
    pub parseFlags: c_int,
    pub properties: c_int,
}

pub(crate) const NO_ID: u32 = u32::MAX;
pub(crate) static TEXT_NAME: &[u8] = b"text\0";
pub(crate) static COMMENT_NAME: &[u8] = b"comment\0";
pub(crate) static VERSION: &[u8] = b"1.0\0";
pub(crate) static UTF8: &[u8] = b"UTF-8\0";

/// Longest UTF-8 text (excluding the NUL byte) stored inline in a node box.
pub(crate) const INLINE_MAX: usize = 21;

/// A C struct in a list linked by `next`.
pub(crate) trait Linked {
    /// # Safety
    ///
    /// `p` is live.
    unsafe fn next(p: *mut Self) -> *mut Self;
}

impl Linked for RawNode {
    unsafe fn next(p: *mut Self) -> *mut Self {
        // SAFETY: the caller's contract.
        unsafe { (*p).next }
    }
}

impl Linked for RawAttr {
    unsafe fn next(p: *mut Self) -> *mut Self {
        // SAFETY: the caller's contract.
        unsafe { (*p).next }
    }
}

impl Linked for RawNs {
    unsafe fn next(p: *mut Self) -> *mut Self {
        // SAFETY: the caller's contract.
        unsafe { (*p).next }
    }
}

/// `first` and everything linked after it; nothing when it is null.
/// The link is read before an item is returned, so the item may be
/// freed.
///
/// # Safety
///
/// The list stays live while the iterator is in use, but for the items
/// already returned.
pub(crate) unsafe fn list<T: Linked>(
    first: *mut T,
) -> impl Iterator<Item = *mut T> {
    let live = |p: *mut T| (!p.is_null()).then_some(p);
    // SAFETY: the caller's contract.
    core::iter::successors(live(first), move |&p| live(unsafe { T::next(p) }))
}

/// A declaration's prefix; `None` for the default namespace.
///
/// # Safety
///
/// As [`str_at`], for the prefix of a live declaration.
pub(crate) unsafe fn ns_prefix<'a>(ns: *mut RawNs) -> Option<&'a str> {
    // SAFETY: the caller's contract.
    unsafe { (!(*ns).prefix.is_null()).then(|| str_at((*ns).prefix)) }
}

/// The `ns` field of an element or attribute; null for other nodes.
///
/// # Safety
///
/// `p` is a live node.
pub(crate) unsafe fn ns_field(p: *mut RawCommon) -> *mut *mut RawNs {
    // SAFETY: the caller's contract.
    unsafe {
        match (*p).r#type {
            EXI_ELEMENT_NODE => &raw mut (*(p as *mut RawNode)).ns,
            EXI_ATTRIBUTE_NODE => &raw mut (*(p as *mut RawAttr)).ns,
            _ => ptr::null_mut(),
        }
    }
}

impl RawNode {
    /// A node of `kind` with no links. Text and comments have their
    /// fixed names.
    pub(crate) fn blank(kind: c_int, doc: *mut RawDoc) -> RawNode {
        let name = match kind {
            EXI_TEXT_NODE => TEXT_NAME.as_ptr(),
            EXI_COMMENT_NODE => COMMENT_NAME.as_ptr(),
            _ => ptr::null(),
        };
        RawNode {
            _private: ptr::null_mut(),
            r#type: kind,
            name,
            children: ptr::null_mut(),
            last: ptr::null_mut(),
            parent: ptr::null_mut(),
            next: ptr::null_mut(),
            prev: ptr::null_mut(),
            doc,
            ns: ptr::null_mut(),
            content: ptr::null_mut(),
            properties: ptr::null_mut(),
            nsDef: ptr::null_mut(),
            psvi: ptr::null_mut(),
            line: 0,
            extra: 0,
            uriId: NO_ID,
            localId: NO_ID,
        }
    }
}

impl RawAttr {
    pub(crate) fn blank(doc: *mut RawDoc) -> RawAttr {
        RawAttr {
            _private: ptr::null_mut(),
            r#type: EXI_ATTRIBUTE_NODE,
            name: ptr::null(),
            children: ptr::null_mut(),
            last: ptr::null_mut(),
            parent: ptr::null_mut(),
            next: ptr::null_mut(),
            prev: ptr::null_mut(),
            doc,
            ns: ptr::null_mut(),
            atype: 0,
            psvi: ptr::null_mut(),
            id: ptr::null_mut(),
            uriId: NO_ID,
            localId: NO_ID,
        }
    }
}

impl RawDtd {
    pub(crate) fn blank(doc: *mut RawDoc) -> RawDtd {
        RawDtd {
            _private: ptr::null_mut(),
            r#type: EXI_DTD_NODE,
            name: ptr::null(),
            children: ptr::null_mut(),
            last: ptr::null_mut(),
            parent: ptr::null_mut(),
            next: ptr::null_mut(),
            prev: ptr::null_mut(),
            doc,
            notations: ptr::null_mut(),
            elements: ptr::null_mut(),
            attributes: ptr::null_mut(),
            entities: ptr::null_mut(),
            ExternalID: ptr::null(),
            SystemID: ptr::null(),
            pentities: ptr::null_mut(),
        }
    }
}

impl RawDoc {
    pub(crate) fn blank() -> RawDoc {
        RawDoc {
            _private: ptr::null_mut(),
            r#type: EXI_DOCUMENT_NODE,
            name: ptr::null_mut(),
            children: ptr::null_mut(),
            last: ptr::null_mut(),
            parent: ptr::null_mut(),
            next: ptr::null_mut(),
            prev: ptr::null_mut(),
            doc: ptr::null_mut(),
            compression: 0,
            standalone: -1,
            intSubset: ptr::null_mut(),
            extSubset: ptr::null_mut(),
            oldNs: ptr::null_mut(),
            version: VERSION.as_ptr(),
            encoding: UTF8.as_ptr(),
            ids: ptr::null_mut(),
            refs: ptr::null_mut(),
            URL: ptr::null(),
            charset: 1,
            dict: ptr::null_mut(),
            psvi: ptr::null_mut(),
            parseFlags: 0,
            properties: 0,
        }
    }
}

const _: () = {
    assert!(core::mem::size_of::<Payload>() == 24);
    assert!(core::mem::size_of::<Extra>() == 32);
    // `slot` and `want_prefix` follow the raw struct with no gap; the
    // only padding is the tail that rounds the box up to `align(8)`.
    assert!(
        core::mem::size_of::<ElemBox>()
            == (core::mem::size_of::<RawNode>() + 8).next_multiple_of(8)
    );
    assert!(
        core::mem::size_of::<AttrBox>()
            == (core::mem::size_of::<RawAttr>() + 8).next_multiple_of(8)
    );
};

// Layout checks: the common part is at the same offsets in every
// struct.
const _: () = {
    use core::mem::offset_of;
    macro_rules! same {
        ($t:ty) => {
            assert!(
                offset_of!($t, _private) == offset_of!(RawCommon, _private)
            );
            assert!(offset_of!($t, r#type) == offset_of!(RawCommon, r#type));
            assert!(offset_of!($t, name) == offset_of!(RawCommon, name));
            assert!(
                offset_of!($t, children) == offset_of!(RawCommon, children)
            );
            assert!(offset_of!($t, last) == offset_of!(RawCommon, last));
            assert!(offset_of!($t, parent) == offset_of!(RawCommon, parent));
            assert!(offset_of!($t, next) == offset_of!(RawCommon, next));
            assert!(offset_of!($t, prev) == offset_of!(RawCommon, prev));
            assert!(offset_of!($t, doc) == offset_of!(RawCommon, doc));
        };
    }
    same!(RawNode);
    same!(RawAttr);
    same!(RawDtd);
    same!(RawDoc);
};
