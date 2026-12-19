// src/dom/links.rs
//
// Links between nodes
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Links of the C structs: lists, parents and walks over raw nodes.

use super::*;

/// `(uriId, localId)` on an element or attribute; `(NO_ID, NO_ID)` on
/// other nodes.
///
/// # Safety
///
/// `p` is a live node.
pub(super) unsafe fn raw_ids(p: *mut RawCommon) -> (u32, u32) {
    // SAFETY: the caller's contract.
    unsafe {
        match (*p).r#type {
            EXI_ELEMENT_NODE => {
                let n = p as *mut RawNode;
                ((*n).uriId, (*n).localId)
            }
            EXI_ATTRIBUTE_NODE => {
                let a = p as *mut RawAttr;
                ((*a).uriId, (*a).localId)
            }
            _ => (NO_ID, NO_ID),
        }
    }
}

/// Every declaration made inside the subtree of `el`.
///
/// # Safety
///
/// `el` is a live element.
pub(super) unsafe fn collect_ns(el: *mut RawNode, out: &mut Vec<*mut RawNs>) {
    // SAFETY: the caller's contract.
    unsafe {
        for element in subtree_elements(el) {
            out.extend(list((*element).nsDef));
        }
    }
}

/// Elements in preorder. The subtree must stay live with unchanged
/// links while the iterator is in use.
pub(super) unsafe fn subtree_elements(
    root: *mut RawNode,
) -> impl Iterator<Item = *mut RawNode> {
    let mut next = Some(root);
    core::iter::from_fn(move || {
        let element = next.take()?;
        // SAFETY: the caller keeps the subtree and links alive.
        unsafe {
            let first_element = |mut node: *mut RawNode| {
                while !node.is_null() && (*node).r#type != EXI_ELEMENT_NODE {
                    node = (*node).next;
                }
                (!node.is_null()).then_some(node)
            };
            next = first_element((*element).children);
            let mut at = element;
            while next.is_none() && at != root {
                next = first_element((*at).next);
                at = (*at).parent;
            }
        }
        Some(element)
    })
}

/// Takes `p` out of its parent's list.
///
/// # Safety
///
/// `p` is a live node; its neighbours and parent are live.
pub(crate) unsafe fn unlink_raw(p: *mut RawCommon) {
    // SAFETY: the caller's contract.
    unsafe {
        let parent = (*p).parent as *mut RawCommon;
        let (prev, next) =
            ((*p).prev as *mut RawCommon, (*p).next as *mut RawCommon);
        if !parent.is_null() {
            if (*p).r#type == EXI_ATTRIBUTE_NODE {
                let el = parent as *mut RawNode;
                if (*el).properties == p as *mut RawAttr {
                    (*el).properties = next as *mut RawAttr;
                }
            } else {
                if (*parent).children == p as *mut RawNode {
                    (*parent).children = next as *mut RawNode;
                }
                if (*parent).last == p as *mut RawNode {
                    (*parent).last = prev as *mut RawNode;
                }
            }
        }
        if !prev.is_null() {
            (*prev).next = next as *mut RawNode;
        }
        if !next.is_null() {
            (*next).prev = prev as *mut RawNode;
        }
        (*p).parent = ptr::null_mut();
        (*p).prev = ptr::null_mut();
        (*p).next = ptr::null_mut();
    }
}

/// Appends an unlinked `child` to `parent`'s children.
///
/// # Safety
///
/// Both live, `child` unlinked.
pub(crate) unsafe fn append_raw(
    parent: *mut RawCommon,
    child: *mut RawCommon,
) {
    // SAFETY: the caller's contract.
    unsafe {
        let last = (*parent).last;
        (*child).parent = parent as *mut RawNode;
        (*child).prev = last;
        (*child).next = ptr::null_mut();
        if last.is_null() {
            (*parent).children = child as *mut RawNode;
        } else {
            (*last).next = child as *mut RawNode;
        }
        (*parent).last = child as *mut RawNode;
    }
}

/// # Safety
///
/// Both live, `sib` linked, `new` unlinked.
pub(crate) unsafe fn insert_before_raw(
    sib: *mut RawCommon,
    new: *mut RawCommon,
) {
    // SAFETY: the caller's contract.
    unsafe {
        let parent = (*sib).parent as *mut RawCommon;
        let prev = (*sib).prev;
        (*new).parent = parent as *mut RawNode;
        (*new).prev = prev;
        (*new).next = sib as *mut RawNode;
        (*sib).prev = new as *mut RawNode;
        if prev.is_null() {
            (*parent).children = new as *mut RawNode;
        } else {
            (*prev).next = new as *mut RawNode;
        }
    }
}

/// # Safety
///
/// As [`insert_before_raw`].
pub(crate) unsafe fn insert_after_raw(
    sib: *mut RawCommon,
    new: *mut RawCommon,
) {
    // SAFETY: the caller's contract.
    unsafe {
        let parent = (*sib).parent as *mut RawCommon;
        let next = (*sib).next;
        (*new).parent = parent as *mut RawNode;
        (*new).next = next;
        (*new).prev = sib as *mut RawNode;
        (*sib).next = new as *mut RawNode;
        if next.is_null() {
            (*parent).last = new as *mut RawNode;
        } else {
            (*next).prev = new as *mut RawNode;
        }
    }
}

/// Appends an attribute to an element's list.
///
/// # Safety
///
/// Both live; `a` unlinked, its `parent` already `el`.
pub(crate) unsafe fn append_attr_raw(el: *mut RawNode, a: *mut RawAttr) {
    // SAFETY: the caller's contract.
    unsafe {
        let mut last = (*el).properties;
        if last.is_null() {
            (*el).properties = a;
        } else {
            while !(*last).next.is_null() {
                last = (*last).next;
            }
            (*last).next = a;
            (*a).prev = last;
        }
        (*a).parent = el;
    }
}
