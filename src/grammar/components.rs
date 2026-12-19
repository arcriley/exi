// src/grammar/components.rs
//
// Schema components to grammars
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Schema components as EXI grammars (EXI §8.5.4): the XSD built-in
//! types, and the states of a type from its attributes and content
//! model. The XSD compiler reads components from XSD documents;
//! `dom::learn` learns them from example documents. Both build their
//! grammars here, so a learned schema and its XSD give the same
//! `.exig`.

mod builtins;
mod content;
mod glushkov;

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

pub(crate) use crate::grammar::informed::simple_states;
use crate::grammar::informed::{
    ElementId, GrammarBuilder, IntegerRep, Prod, Representation, SimpleTypeId,
    TypeId, local_first,
};
use crate::value::{BinaryKind, DateTimeKind};
use crate::{Error, ErrorKind, OwnedName, Result};

pub(crate) use builtins::{Builtins, Prim, rep_for};
#[cfg(feature = "xsd")]
pub(crate) use builtins::{SInfo, plain_string};
use content::content_states;
use glushkov::{Glushkov, TermKey, WORK_PER_STATE, too_many_states};

/// The XML Schema namespace.
pub(crate) const XS: &str = "http://www.w3.org/2001/XMLSchema";

/// The most states a content model may have, by default.
pub(crate) const MAX_STATES: usize = 65536;

// The learner makes no wildcards or `xs:all`.
#[cfg_attr(not(feature = "xsd"), allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Wild {
    Any,
    /// URIs, sorted.
    List(Vec<String>),
}

#[derive(Clone, Debug)]
pub(crate) struct AttrUse {
    pub(crate) name: OwnedName,
    pub(crate) ty: SimpleTypeId,
    pub(crate) required: bool,
}

// The learner makes no wildcards or `xs:all`.
#[cfg_attr(not(feature = "xsd"), allow(dead_code))]
#[derive(Clone, Debug)]
pub(crate) enum Term {
    /// The element and the ones its substitution group adds, sorted by
    /// name.
    Elem(Vec<(ElementId, OwnedName)>),
    Any(Wild),
    Seq(Vec<Particle>),
    Choice(Vec<Particle>),
    All(Vec<Particle>),
}

#[derive(Clone, Debug)]
pub(crate) struct Particle {
    pub(crate) term: Term,
    pub(crate) min: u64,
    pub(crate) max: Option<u64>,
}

#[derive(Clone, Debug)]
pub(crate) enum Content {
    Empty,
    Simple(SimpleTypeId),
    Model(Particle),
}

/// A type's parts, before states are made.
#[derive(Clone, Debug)]
pub(crate) struct Parts {
    pub(crate) attrs: Vec<AttrUse>,
    pub(crate) wild: Option<Wild>,
    pub(crate) content: Content,
    pub(crate) mixed: bool,
}

/// anyType (EXI §8.5.4.1.3.3): any attributes, then any content,
/// mixed.
pub(crate) fn ur_states(s: SimpleTypeId) -> Vec<Vec<Prod>> {
    alloc::vec![
        alloc::vec![
            Prod::AtAny { next: 0 },
            Prod::SeAny { next: 1 },
            Prod::EE,
            Prod::Ch { ty: s, next: 1 }
        ],
        alloc::vec![
            Prod::SeAny { next: 1 },
            Prod::EE,
            Prod::Ch { ty: s, next: 1 }
        ],
    ]
}

/// The states of a complex type: attribute states, then content
/// states.
pub(crate) fn assemble(
    p: &Parts,
    string: SimpleTypeId,
    max_states: usize,
) -> Result<Vec<Vec<Prod>>> {
    let content = match &p.content {
        Content::Empty if p.mixed => alloc::vec![alloc::vec![
            Prod::EE,
            Prod::Ch { ty: string, next: 0 }
        ]],
        Content::Empty => alloc::vec![alloc::vec![Prod::EE]],
        Content::Simple(st) => simple_states(*st),
        Content::Model(m) => content_states(m, p.mixed, string, max_states)?,
    };
    let mut attrs = p.attrs.clone();
    attrs.sort_by(|a, b| local_first(&a.name).cmp(&local_first(&b.name)));
    let n = attrs.len() as u32;
    let wild: Vec<Prod> = match &p.wild {
        None => Vec::new(),
        Some(Wild::Any) => alloc::vec![Prod::AtAny { next: 0 }],
        Some(Wild::List(us)) => us
            .iter()
            .map(|u| Prod::AtUri { uri: u.as_str().into(), next: 0 })
            .collect(),
    };
    let with_wild = |state: u32| {
        wild.iter().map(|w| w.map_next(|_| state)).collect::<Vec<_>>()
    };
    // The start tag's last state is a copy of the content's first,
    // with the wildcard; without a wildcard it is the content's
    // first state itself.
    let copy = !wild.is_empty();
    let off = n + copy as u32;
    let shift = |prods: &[Prod]| {
        prods.iter().map(|q| q.map_next(|n| n + off)).collect::<Vec<_>>()
    };
    // Built from the last start tag state back to the first.
    let mut out: Vec<Vec<Prod>> =
        Vec::with_capacity(off as usize + content.len());
    let mut after: Vec<Prod> = shift(&content[0]);
    if copy {
        after.extend(with_wild(n));
        out.push(after.clone());
    }
    for i in (0..n).rev() {
        let a = &attrs[i as usize];
        // State i + 1 is the next attribute's, or, after the last,
        // the copy or the content's first state: both are number n.
        let next = i + 1;
        let mut s =
            alloc::vec![Prod::At { name: a.name.clone(), ty: a.ty, next }];
        s.extend(with_wild(i));
        if !a.required {
            s.extend(
                after
                    .iter()
                    .filter(|q| {
                        !matches!(q, Prod::AtAny { .. } | Prod::AtUri { .. })
                    })
                    .cloned(),
            );
        }
        sort_prods(&mut s);
        after = s.clone();
        out.push(s);
    }
    out.reverse();
    out.extend(content.iter().map(|c| shift(c)));
    for s in &mut out {
        sort_prods(s);
    }
    Ok(out)
}

/// Orders a state's productions as EXI assigns event codes: attributes
/// by local name then URI, then AT(uri:*) by URI, AT(*), the SE
/// productions in the order given (schema order), SE(uri:*), SE(*), EE,
/// CH. The sort is stable, so SE order is kept.
pub(crate) fn sort_prods(s: &mut Vec<Prod>) {
    s.sort_by(Prod::code_order);
    s.dedup_by(|a, b| match (&*a, &*b) {
        (Prod::AtAny { .. }, Prod::AtAny { .. }) | (Prod::EE, Prod::EE) => {
            true
        }
        (Prod::At { name: x, .. }, Prod::At { name: y, .. }) => x == y,
        (Prod::AtUri { uri: x, .. }, Prod::AtUri { uri: y, .. }) => x == y,
        _ => false,
    });
}
