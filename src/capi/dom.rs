// src/capi/dom.rs
//
// Libxml2-style C document tree API
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! The C DOM: libxml2's tree API (`tree.h`, `parser.h`) under `exi`
//! names (feature `capi` with `dom`). `include/exi_dom.h` declares it;
//! `include/exi_libxml_compat.h` maps libxml2's names onto it.
//!
//! # Conventions, as libxml2
//!
//! | Rule | Detail |
//! |---|---|
//! | Strings | `exiChar*`: NUL-terminated UTF-8. Input that is not UTF-8 makes the call fail |
//! | Failure | NULL, or -1 for `int` results |
//! | Strings returned | malloc'd; free with `exiFree` |
//! | Nodes | owned by their document; `exiFreeNode` frees one (unlinking it first, which libxml2 leaves to the caller) |
//! | Threads | one thread at a time per document, and per string tables |
//!
//! # Where libexi differs from libxml2
//!
//! | | libexi |
//! |---|---|
//! | String tables | Documents made without `exiNewDocWithStrings` share their thread's tables, so names compare as integers across them: `uriId`/`localId` in each node |
//! | Nodes made without a document | `exiNewNode`, `exiNewText`, `exiNewComment`, `exiNewPI` and `exiNewProp(NULL, …)` make nodes in a holding document of the thread. Adding one to a document moves it there, keeping its pointer |
//! | Unlinked nodes | an unlinked element's `ns` is NULL until it is placed again: its declaration may have been freed with its old parent |
//! | `exiNewChild` | `content` is text, as `xmlNewTextChild`; no entity references are parsed |
//! | `exiNewNs` | `exiNewNs(el, href, NULL)` returns NULL when `el` has no namespace (a default declaration would move `el` into that namespace); libxml2 allows it |
//! | Typed values | text nodes from schema-informed streams may have `content` NULL: `exiNodeGetContent` and `exiNodeGetValue` give the value |
//! | Encodings | UTF-8 only; the `encoding` arguments are ignored |
//! | `exiCopyNode` | `extended` 0 copies as 2 (with properties and namespaces) |
//! | `format` arguments | ignored: no indentation is added |

#![allow(non_snake_case)]

use core::ffi::{c_char, c_int, c_long, c_ulong, c_void};
use core::mem::ManuallyDrop;
use core::ptr;
use std::boxed::Box;
use std::string::{String, ToString};
use std::thread_local;
use std::vec::Vec;

use super::imp::{Scratch, guard, value_from};
use super::{
    EXI_E_ARG, EXI_E_INTERNAL, EXI_E_STATE, EXI_OK, exi_reader, exi_status,
    exi_strings, exi_value, exi_writer,
};
use crate::dom::raw::*;
use crate::dom::{Document, DocumentBuilder, NodeId, NodeKind};
use crate::strings::{GlobalConfig, GlobalStrings};
use crate::{Error, Event, EventSink, Name, Result, Step};

mod document;
mod create;
mod links;
mod content;
mod attributes;
mod namespaces;
mod walk;
mod io;

pub use document::*;
pub use create::*;
pub use links::*;
pub use content::*;
pub use attributes::*;
pub use namespaces::*;
pub use walk::*;
pub use io::*;

unsafe extern "C" {
    fn malloc(n: usize) -> *mut c_void;
    fn free(p: *mut c_void);
}

pub type exiChar = u8;
pub type exiDocPtr = *mut RawDoc;
pub type exiNodePtr = *mut RawNode;
pub type exiAttrPtr = *mut RawAttr;
pub type exiNsPtr = *mut RawNs;
pub type exiDtdPtr = *mut RawDtd;

/// `XML_PARSE_NOBLANKS`: leave out whitespace-only text.
pub const EXI_PARSE_NOBLANKS: c_int = 1 << 8;
/// `XML_PARSE_NODICT`: accepted and ignored; libexi's names are always
/// shared.
pub const EXI_PARSE_NODICT: c_int = 1 << 12;

// ----- thread defaults -----

thread_local! {
    /// The thread's string tables, for documents made without explicit ones. Never freed:
    /// documents of the thread may live until its end.
    static DEFAULT: &'static GlobalStrings = Box::leak(Box::new(GlobalStrings::new(GlobalConfig::new()).expect("default string tables")));
    static NURSERY: Nursery = Nursery(Document::new(default_strings()).into_raw());
}

struct Nursery(*mut RawDoc);

impl Drop for Nursery {
    fn drop(&mut self) {
        // SAFETY: made by `into_raw` for this thread; freed once, at
        // thread exit.
        drop(unsafe { Document::<'static>::from_raw(self.0) });
    }
}

fn default_strings() -> &'static GlobalStrings {
    DEFAULT.with(|s| *s)
}

fn nursery() -> *mut RawDoc {
    NURSERY.with(|n| n.0)
}

/// The nursery, for a new node: its text goes first when no node is
/// left in it, so nodes made and freed there do not grow it.
fn nursery_for_new() -> *mut RawDoc {
    let n = nursery();
    // SAFETY: the nursery is live for the thread.
    if let Some(mut d) = unsafe { doc(n) } {
        d.drop_unused_text();
    }
    n
}

// ----- helpers -----

/// The document behind a document pointer.
///
/// # Safety
///
/// `d` is NULL or a live document from this API.
unsafe fn doc<'a>(d: *const RawDoc) -> Option<ManuallyDrop<Document<'a>>> {
    // SAFETY: the caller's contract; the type field guards against
    // stray pointers.
    unsafe {
        (!d.is_null() && (*d).r#type == EXI_DOCUMENT_NODE)
            .then(|| Document::borrow_raw(d as *mut RawDoc))
    }
}

/// A node's document and id.
///
/// # Safety
///
/// `n` is NULL or a live node from this API.
unsafe fn node<'a>(
    n: *const RawCommon,
) -> Option<(ManuallyDrop<Document<'a>>, NodeId)> {
    if n.is_null() {
        return None;
    }
    // SAFETY: the caller's contract.
    unsafe {
        let d = if (*n).r#type == EXI_DOCUMENT_NODE {
            n as *const RawDoc
        } else {
            (*n).doc as *const RawDoc
        };
        let d = doc(d)?;
        let id = d.live_node_id(n.cast_mut())?;
        Some((d, id))
    }
}

/// A C string as `&str`; `None` for NULL or bytes that are not UTF-8.
///
/// # Safety
///
/// `p` is NULL or NUL-terminated.
unsafe fn cs<'a>(p: *const exiChar) -> Option<&'a str> {
    if p.is_null() {
        return None;
    }
    // SAFETY: the caller's contract.
    unsafe { core::ffi::CStr::from_ptr(p.cast()).to_str().ok() }
}

/// A string that may be NULL: `Some(None)` for NULL, and `None` when
/// it is not UTF-8, for the caller to refuse rather than take as NULL.
///
/// # Safety
///
/// `p` is NULL or NUL-terminated.
unsafe fn cs_opt<'a>(p: *const exiChar) -> Option<Option<&'a str>> {
    if p.is_null() {
        return Some(None);
    }
    // SAFETY: the caller's contract.
    unsafe { cs(p) }.map(Some)
}

/// At most `len` bytes, ending at a NUL as C strings do.
///
/// # Safety
///
/// `p` is NULL or valid for `len` bytes.
unsafe fn cs_len<'a>(p: *const exiChar, len: c_int) -> Option<&'a str> {
    if p.is_null() || len < 0 {
        return None;
    }
    // SAFETY: the caller's contract.
    let b = unsafe { core::slice::from_raw_parts(p, len as usize) };
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    core::str::from_utf8(&b[..end]).ok()
}

/// A malloc'd NUL-terminated copy, for the caller to `exiFree`.
fn out_str(s: &str) -> *mut exiChar {
    // SAFETY: a fresh allocation of `len + 1` bytes, filled before it
    // is returned.
    unsafe {
        let p = malloc(s.len() + 1) as *mut u8;
        if p.is_null() {
            return p;
        }
        ptr::copy_nonoverlapping(s.as_ptr(), p, s.len());
        *p.add(s.len()) = 0;
        p
    }
}

fn ptr_of(d: &Document<'_>, n: Option<NodeId>) -> *mut RawNode {
    n.map_or(ptr::null_mut(), |n| d.raw(n) as *mut RawNode)
}

/// The namespace an `exiNs` names: URI and prefix.
///
/// # Safety
///
/// `ns` is NULL or live.
unsafe fn ns_name<'a>(ns: *const RawNs) -> (&'a str, Option<&'a str>) {
    if ns.is_null() {
        return ("", None);
    }
    // SAFETY: the caller's contract.
    unsafe { (cs((*ns).href).unwrap_or(""), cs((*ns).prefix)) }
}

/// Makes `n` a node of `d`'s document, moving it there if it is another
/// document's.
fn bring(d: &mut Document<'_>, n: *mut RawCommon) -> Option<NodeId> {
    // SAFETY: `n` is a live node of some document of this API.
    let (mut from, id) = unsafe { node(n)? };
    if from.as_raw() == d.as_raw() {
        Some(id)
    } else {
        d.adopt(&mut from, id).ok()
    }
}
