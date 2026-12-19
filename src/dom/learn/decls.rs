// src/dom/learn/decls.rs
//
// Declarations
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! The declarations of one schema document.

use super::*;

/// A simple type: a built-in name, or a restriction of one.
pub(super) enum Simple {
    Builtin(&'static str),
    Range(&'static str, i64, i64),
    Enumeration(Vec<String>),
}

/// One schema document's declarations, in the order its text lists
/// them.
pub(super) struct Decls {
    pub(super) ns: String,
    /// The prefix of `ns` in every document; `None` for no namespace.
    pub(super) prefix: Option<String>,
    pub(super) location: String,
    /// The namespaces the declarations refer to, this one included.
    pub(super) refs: BTreeSet<String>,
    /// Named restrictions, in the order they were first needed.
    pub(super) types: Vec<NamedType>,
    pub(super) elements: Vec<ElemDecl>,
    /// Global attributes: local name and type.
    pub(super) attributes: Vec<(String, TypeRef)>,
}

/// A restriction of a built-in type.
pub(super) struct NamedType {
    pub(super) name: String,
    pub(super) base: &'static str,
    pub(super) facets: Facets,
}

pub(super) enum Facets {
    Range(i64, i64),
    Enumeration(Vec<String>),
}

/// A simple type: a built-in's local name, or a named type in the same
/// document.
pub(super) enum TypeRef {
    Builtin(&'static str),
    Named(String),
}

pub(super) struct ElemDecl {
    pub(super) local: String,
    pub(super) nillable: bool,
    pub(super) body: Body,
}

pub(super) enum Body {
    /// Text only, no attributes.
    Simple(TypeRef),
    Complex {
        mixed: bool,
        attrs: Vec<AttrDecl>,
        content: ContentDecl,
    },
}

pub(super) enum ContentDecl {
    /// Text only, beside attributes.
    Simple(TypeRef),
    Empty,
    Sequence(Vec<ChildDecl>),
    /// Any number of the children, in any order.
    Choice(Vec<ChildDecl>),
}

pub(super) struct ChildDecl {
    pub(super) uri: String,
    pub(super) local: String,
    pub(super) optional: bool,
    pub(super) repeats: bool,
}

pub(super) struct AttrDecl {
    pub(super) uri: String,
    pub(super) local: String,
    /// `None` for a reference to a global attribute.
    pub(super) ty: Option<TypeRef>,
    pub(super) required: bool,
}

impl Decls {
    /// A slot's type: a built-in, or a new named restriction called
    /// `name`, made unique in this document.
    pub(super) fn simple(&mut self, s: Simple, name: &str) -> TypeRef {
        let (base, facets) = match s {
            Simple::Builtin(b) => return TypeRef::Builtin(b),
            Simple::Range(b, lo, hi) => (b, Facets::Range(lo, hi)),
            Simple::Enumeration(vs) => ("string", Facets::Enumeration(vs)),
        };
        let mut n = ncname(name);
        let mut i = 2;
        while self.types.iter().any(|t| t.name == n) {
            n = format!("{}{i}", ncname(name));
            i += 1;
        }
        self.types.push(NamedType { name: n.clone(), base, facets });
        TypeRef::Named(n)
    }
}

/// A name made an NCName: other characters become `_`.
fn ncname(s: &str) -> String {
    let mut out: String = s
        .chars()
        .map(|c| {
            if crate::xml::chars::is_name_char(c) && c != ':' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if !out
        .chars()
        .next()
        .is_some_and(|c| crate::xml::chars::is_name_start(c) && c != ':')
    {
        out.insert(0, '_');
    }
    out
}
