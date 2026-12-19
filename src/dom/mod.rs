// src/dom/mod.rs
//
// Document tree API
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! A [`Document`] holds a tree of nodes in libxml2's layout: elements,
//! attributes, text, comments, processing instructions, entity
//! references and a DOCTYPE. The operations are libxml2's tree
//! functions (`tree.h`), under Rust names:
//!
//! | libxml2 | here |
//! |---|---|
//! | `xmlNewDoc` | [`Document::new`] |
//! | `xmlDocGetRootElement`, `xmlDocSetRootElement` | [`root`](Document::root), [`set_root`](Document::set_root) |
//! | `xmlNewDocNode`, `xmlNewDocText`, `xmlNewDocComment`, `xmlNewDocPI` | [`new_element`](Document::new_element), [`new_text`](Document::new_text), [`new_comment`](Document::new_comment), [`new_pi`](Document::new_pi) |
//! | `xmlNewChild`, `xmlNewTextChild` | [`new_child`](Document::new_child) |
//! | `xmlAddChild`, `xmlAddPrevSibling`, `xmlAddNextSibling` | [`append_child`](Document::append_child), [`insert_before`](Document::insert_before), [`insert_after`](Document::insert_after) |
//! | `xmlUnlinkNode`, `xmlFreeNode`, `xmlReplaceNode` | [`unlink`](Document::unlink), [`remove`](Document::remove), [`replace`](Document::replace) |
//! | `xmlCopyNode`, `xmlDocCopyNode` | [`copy`](Document::copy), [`import`](Document::import) |
//! | `xmlNodeGetContent`, `xmlNodeSetContent`, `xmlNodeAddContent` | [`content`](Document::content), [`set_content`](Document::set_content), [`add_content`](Document::add_content) |
//! | `xmlSetProp`, `xmlSetNsProp`, `xmlGetProp`, `xmlGetNsProp`, `xmlHasNsProp`, `xmlUnsetNsProp` | [`set_attribute`](Document::set_attribute), [`attribute`](Document::attribute), [`attribute_node`](Document::attribute_node), [`remove_attribute`](Document::remove_attribute) |
//! | `xmlNewNs`, `xmlSearchNs`, `xmlSearchNsByHref` | [`declare_ns`](Document::declare_ns), [`search_ns`](Document::search_ns), [`search_ns_by_href`](Document::search_ns_by_href) |
//! | `xmlFirstElementChild`, `xmlNextElementSibling`, `xmlChildElementCount` … | [`first_element_child`](Document::first_element_child), [`next_element_sibling`](Document::next_element_sibling), [`child_element_count`](Document::child_element_count) … |
//! | `xmlGetNodePath`, `xmlIsBlankNode` | [`path`](Document::path), [`is_blank`](Document::is_blank) |
//!
//! C programs get the same tree as libxml2's structs (`exiNode`,
//! `exiAttr` … in `include/exi_dom.h`), so code that walks
//! `node->children` and `cur->next` ports with a change of prefix
//! ([`raw`]).
//!
//! # Where libexi differs from libxml2
//!
//! | | libxml2 | libexi |
//! |---|---|---|
//! | Names | strings | strings, and the name's ids in the global string tables: compare names as integers with [`global_name`](Document::global_name) and [`lookup_name`](Document::lookup_name) |
//! | Values | text | typed values from schema-informed streams stay typed ([`value`](Document::value)); text is made when asked for ([`content`](Document::content)) |
//! | Nodes | created without a document | created in a document; moved between documents with [`import`](Document::import) |
//! | Text | `xmlAddChild` merges adjacent text nodes | Rust: never merged. C: merged, as libxml2 does |
//! | Input and output | the parser and serializer | any layer 1 source and sink: XML text, EXI, or the application's own events ([`Document::read`], [`Document::write`]) |
//! | Handles in Rust | pointers | [`NodeId`]s, checked: an id of a freed node panics instead of reading freed memory |
//!
//! # Example
//!
//! ```
//! # #[cfg(feature = "xml")] {
//! use exi::dom::{Document, NodeKind};
//! use exi::strings::{GlobalConfig, GlobalStrings};
//!
//! let strings = GlobalStrings::new(GlobalConfig::new())?;
//! let mut doc = Document::parse_xml(&strings, br#"<feed xmlns="http://www.w3.org/2005/Atom"><title>News</title><entry id="1"/></feed>"#)?;
//! let feed = doc.root().unwrap();
//! let title = doc.first_element_child(feed).unwrap();
//! assert_eq!(doc.content(title), "News");
//!
//! let entry = doc.new_child(feed, ("http://www.w3.org/2005/Atom", "entry"), None)?;
//! doc.set_attribute(entry, "id", "2")?;
//! assert_eq!(doc.child_element_count(feed), 3);
//! assert_eq!(doc.attribute(entry, "id").as_deref(), Some("2"));
//!
//! // Names compare as integers.
//! let entry_name = doc.lookup_name("http://www.w3.org/2005/Atom", "entry").unwrap();
//! let entries = doc.children(feed).filter(|&n| doc.global_name(n) == Some(entry_name)).count();
//! assert_eq!(entries, 2);
//!
//! assert_eq!(doc.to_xml()?, r#"<feed xmlns="http://www.w3.org/2005/Atom"><title>News</title><entry id="1"/><entry id="2"/></feed>"#);
//! # }
//! # Ok::<(), exi::Error>(())
//! ```

mod adopt;
mod arena;
mod attr;
mod builder;
mod content;
mod copy;
mod create;
mod edit;
mod events;
mod held;
mod insert;
mod io;
#[cfg(feature = "xml")]
pub mod learn;
mod links;
mod names;
mod node;
mod ns;
#[cfg(feature = "xml")]
mod options;
#[cfg(feature = "xml")]
mod parse;
mod path;
pub mod raw;
mod repair;
mod slots;
mod tree;

#[cfg(feature = "std")]
pub use arena::release_cache;
pub use builder::DocumentBuilder;
pub use events::DocEvents;
pub use node::{Children, NodeId, NodeKind};
#[cfg(feature = "xml")]
pub use options::XmlParseOptions;

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::marker::PhantomData;
use core::ptr::{self, NonNull};

use hashbrown::HashSet;
use rustc_hash::FxBuildHasher;

use crate::strings::{
    GlobalStrings, GlobalTable, Held, Kind, Local, Prefix, StrId, Uri,
};
use crate::{
    AsName, Doctype, Error, ErrorKind, GlobalName, Name, OwnedValue, Result,
    Value,
};

use arena::NodeArena;
use held::{IdSet, name_str, release_held};
pub(crate) use links::{
    append_attr_raw, append_raw, insert_after_raw, insert_before_raw,
    unlink_raw,
};
use links::{collect_ns, raw_ids, subtree_elements};
use raw::*;

const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
const XMLNS_NS: &str = "http://www.w3.org/2000/xmlns/";

fn check_attribute_name(name: Name<'_>) -> Result<()> {
    if name.uri() == XMLNS_NS
        || name.prefix() == Some("xmlns")
        || name.is("", "xmlns")
    {
        return Err(arg("namespace declarations are made with declare_ns"));
    }
    Ok(())
}

/// Where a missing namespace declaration is made.
#[derive(Copy, Clone, PartialEq, Eq)]
enum Declare {
    /// On the element itself.
    Here,
    /// Prefixed ones on this ancestor (a copy's root); default ones on
    /// the element.
    At(*mut RawNode),
    /// Nowhere: the element is detached; its `ns` stays NULL until it
    /// is placed.
    No,
}

/// The document's heap block. `raw` is first, so a `*mut RawDoc` is a
/// `*mut DocInner`.
#[repr(C)]
pub(crate) struct DocInner<'g> {
    pub raw: RawDoc,
    pub strings: &'g GlobalStrings,
    arena: NodeArena,
    /// Slot pointers (null when freed), parallel to `gens`.
    ptrs: Vec<*mut RawCommon>,
    gens: Vec<u32>,
    free: Vec<u32>,
    /// Slots whose nodes own an external heap allocation (`EXI_DTD_NODE`,
    /// elements with `nsDef`, or `NodeBox` with `Text`/`Typed`/`Name`/`Pi`).
    heap_nodes: Vec<u32>,
    held_uris: IdSet,
    held_locals: IdSet,
    held_prefixes: IdSet,
    /// The number of the next generated prefix (`ns1`, `ns2`, …).
    ns_count: u32,
    /// True once any non-empty default namespace (`xmlns="..."`) has been
    /// declared or adopted in this document. When false, elements in no
    /// namespace cannot inherit a default namespace.
    has_default_ns: bool,
    url: Option<CBuf>,
    /// Storage the C API keeps per document (typed value views).
    pub(crate) c_scratch: Option<Box<dyn core::any::Any>>,
}

/// A document tree. See the [module documentation](self).
///
/// Every node belongs to one document and lives until it is removed or
/// the document is dropped; unlinked nodes are still the document's,
/// and are freed with it.
///
/// ```
/// use exi::dom::Document;
/// # use exi::strings::{GlobalConfig, GlobalStrings};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// let mut doc = Document::new(&strings);
/// let root = doc.new_element("root")?;
/// let loose = doc.new_text("in no tree");
/// doc.set_root(root)?;
/// assert_eq!(doc.parent(loose), None);
/// assert!(doc.contains(loose));                   // still the document's
/// # Ok::<(), exi::Error>(())
/// ```
pub struct Document<'g> {
    inner: NonNull<DocInner<'g>>,
    _strings: PhantomData<&'g GlobalStrings>,
}

impl Drop for Document<'_> {
    fn drop(&mut self) {
        let d = self.inner.as_ptr();
        // SAFETY: the block and every node in the slots are ours, freed
        // once here. External heap payloads and retained strings are
        // released before freeing the arena chunks.
        unsafe {
            {
                let inner = &mut *d;
                for slot in inner.heap_nodes.drain(..) {
                    let p = inner.ptrs[slot as usize];
                    if p.is_null() {
                        continue;
                    }
                    match (*p).r#type {
                        EXI_ELEMENT_NODE => {
                            let el = p as *mut RawNode;
                            let ns = core::mem::replace(
                                &mut (*el).nsDef,
                                ptr::null_mut(),
                            );
                            free_ns_list(ns);
                        }
                        EXI_DTD_NODE => {
                            inner.ptrs[slot as usize] = ptr::null_mut();
                            drop_node_payload(p);
                        }
                        _ => drop_node_payload(p),
                    }
                }
                release_held::<Uri>(inner);
                release_held::<Local>(inner);
                release_held::<Prefix>(inner);
                inner.arena.drop_all(&inner.ptrs);
                free_ns_list(inner.raw.oldNs);
            }
            drop(Box::from_raw(d));
        }
    }
}

/// Whether `s` is XML whitespace only, or empty.
fn is_space(s: &str) -> bool {
    s.bytes().all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
}

impl DocInner<'_> {
    /// Frees a node's slot: ids of the node are no longer valid.
    fn release_slot(&mut self, slot: u32) {
        let i = slot as usize;
        self.ptrs[i] = ptr::null_mut();
        self.gens[i] = self.gens[i].wrapping_add(1);
        self.free.push(slot);
    }
}

/// Frees a list of namespace declarations.
///
/// # Safety
///
/// Each entry is a live `NsBox`, freed once.
unsafe fn free_ns_list(ns: *mut RawNs) {
    // SAFETY: the caller's contract.
    unsafe {
        for ns in list(ns) {
            drop(Box::from_raw(ns as *mut NsBox<'_>));
        }
    }
}

fn arg(detail: &'static str) -> Error {
    Error::new(ErrorKind::Arg, detail)
}

impl<'g> Document<'g> {
    /// An empty document whose names are kept in `strings`. Documents
    /// sharing one `GlobalStrings` give the same name the same ids.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let doc = Document::new(&strings);
    /// assert_eq!(doc.root(), None);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn new(strings: &'g GlobalStrings) -> Document<'g> {
        let inner = Box::new(DocInner {
            raw: RawDoc::blank(),
            strings,
            arena: NodeArena::new(),
            ptrs: Vec::new(),
            gens: Vec::new(),
            free: Vec::new(),
            heap_nodes: Vec::new(),
            held_uris: IdSet::new(),
            held_locals: IdSet::new(),
            held_prefixes: IdSet::new(),
            ns_count: 0,
            has_default_ns: false,
            url: None,
            c_scratch: None,
        });
        let p = Box::into_raw(inner);
        // SAFETY: `p` is the new block; slot 0 is the document itself.
        unsafe {
            (*p).raw.doc = p as *mut RawDoc;
            (*p).ptrs.push(p as *mut RawCommon);
            (*p).gens.push(0);
            NodeArena::settle(&raw mut (*p).arena);
        }
        Document {
            inner: NonNull::new(p).expect("Box is not null"),
            _strings: PhantomData,
        }
    }

    /// Gives the document to C: `exiDocPtr`. Take it back with
    /// [`from_raw`](Self::from_raw) to free it.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let raw = Document::new(&strings).into_raw();
    /// // The pointer came from into_raw and this takes back sole ownership.
    /// let doc = unsafe { Document::from_raw(raw) };
    /// assert_eq!(doc.as_raw(), raw.cast_const());
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn into_raw(self) -> *mut RawDoc {
        let p = self.doc_ptr();
        core::mem::forget(self);
        p
    }

    /// Takes back a document given away with [`into_raw`](Self::into_raw).
    ///
    /// # Safety
    ///
    /// `p` came from `into_raw` of a document whose strings outlive
    /// `'g`, and is not used after the returned document is dropped.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let raw = Document::new(&strings).into_raw();
    /// // The pointer came from into_raw and this takes back sole ownership.
    /// let doc = unsafe { Document::from_raw(raw) };
    /// assert_eq!(doc.as_raw(), raw.cast_const());
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub unsafe fn from_raw(p: *mut RawDoc) -> Document<'g> {
        Document {
            inner: NonNull::new(p as *mut DocInner<'g>)
                .expect("a document pointer"),
            _strings: PhantomData,
        }
    }

    /// The document behind `p`, borrowed: not freed when the result is
    /// dropped.
    ///
    /// # Safety
    ///
    /// As [`from_raw`](Self::from_raw), and no other `Document` for `p` is in use.
    #[cfg_attr(not(feature = "capi"), allow(dead_code))] // for the C API
    pub(crate) unsafe fn borrow_raw(
        p: *mut RawDoc,
    ) -> core::mem::ManuallyDrop<Document<'g>> {
        // SAFETY: the caller's contract.
        core::mem::ManuallyDrop::new(unsafe { Self::from_raw(p) })
    }

    #[cfg_attr(not(feature = "capi"), allow(dead_code))] // for the C API
    pub(crate) fn scratch(&mut self) -> &mut Option<Box<dyn core::any::Any>> {
        &mut self.dm().c_scratch
    }

    fn d(&self) -> &DocInner<'g> {
        // SAFETY: the block lives as long as `self`.
        unsafe { self.inner.as_ref() }
    }

    fn dm(&mut self) -> &mut DocInner<'g> {
        // SAFETY: as `d`, borrowed mutably through `&mut self`.
        unsafe { self.inner.as_mut() }
    }

    /// Frees the arena's text when no node is left to use it: text
    /// otherwise lives as long as the document, and the C API's
    /// nursery lives as long as its thread. A node moved to another
    /// document took a copy of its text along.
    #[cfg(any(feature = "capi", test))]
    pub(crate) fn drop_unused_text(&mut self) {
        let d = self.dm();
        // Slot 0 is the document.
        if d.free.len() + 1 == d.ptrs.len() {
            d.arena.drop_text();
        }
    }

    fn doc_ptr(&self) -> *mut RawDoc {
        self.inner.as_ptr() as *mut RawDoc
    }

    /// The C view of this document: `exiDocPtr`.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let doc = Document::new(&strings);
    /// assert!(!doc.as_raw().is_null());
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn as_raw(&self) -> *const RawDoc {
        self.doc_ptr()
    }

    /// The string tables this document's names are in.
    ///
    /// ```
    /// use exi::dom::Document;
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let doc = Document::new(&strings);
    /// assert!(core::ptr::eq(doc.strings(), &strings));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn strings(&self) -> &'g GlobalStrings {
        self.d().strings
    }

    pub(crate) fn has_default_ns(&self) -> bool {
        self.d().has_default_ns
    }
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;
    use crate::strings::GlobalConfig;

    #[test]
    fn deep_namespace_repair_and_removal_on_a_small_stack() {
        std::thread::Builder::new()
            .stack_size(96 * 1024)
            .spawn(|| {
                let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
                let mut doc = Document::new(&strings);
                let root = doc.new_element("root").unwrap();
                let mut parent = root;
                for _ in 0..4096 {
                    let child = doc.new_element("child").unwrap();
                    // SAFETY: link live nodes directly to construct a
                    // deep fixture without repairing the tree at every
                    // insertion.
                    unsafe { append_raw(doc.p(parent), doc.p(child)) };
                    parent = child;
                }
                let attr = doc.set_attribute(parent, "label", "leaf").unwrap();
                doc.set_root(root).unwrap();
                assert_eq!(
                    doc.attribute(parent, "label").as_deref(),
                    Some("leaf")
                );
                doc.remove(root);
                assert!(doc.root().is_none());
                assert!(!doc.contains(root));
                assert!(!doc.contains(parent));
                assert!(!doc.contains(attr));
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
