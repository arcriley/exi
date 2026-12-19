// src/grammar/informed/schema.rs
//
// The built grammars
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! The built form, used by readers and writers.

use super::*;

/// A production with its terminal resolved to fixed name numbers.
#[derive(Clone, Debug)]
pub(crate) struct IProd {
    pub term: Terminal,
    pub next: u32,
    /// The value's type: AT(name) and CH.
    pub ty: Option<SimpleTypeId>,
    /// The element: SE(name).
    pub elem: Option<ElementId>,
}

#[derive(Clone, Debug)]
pub(crate) struct TypeDef {
    pub name: Option<OwnedName>,
    pub states: Vec<Vec<IProd>>,
    pub content: u32,
    pub castable: bool,
    /// Named types `xsi:type` may name where this type is expected
    /// (itself included).
    pub casts: Vec<TypeId>,
}

/// The content of a type with none: EE alone (EXI 8.5.4.1.3.2).
static NO_CONTENT: [IProd; 1] =
    [IProd { term: Terminal::EE, next: 0, ty: None, elem: None }];

impl TypeDef {
    /// The productions of `state`. A type whose states all take
    /// attributes has `content` one past them, and `.exig` keeps no
    /// state for its content: that state is EE alone. Content that is
    /// not declared moves there in streams that are not strict.
    pub fn state(&self, state: u32) -> &[IProd] {
        self.states.get(state as usize).map_or(&NO_CONTENT, Vec::as_slice)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ElemDef {
    pub name: OwnedName,
    pub id: NameId,
    pub ty: TypeId,
    pub nillable: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Schema {
    pub simple: Vec<Representation>,
    pub types: Vec<TypeDef>,
    pub elements: Vec<ElemDef>,
    /// Global declarations, sorted by local name then URI.
    pub globals: Vec<ElementId>,
    /// Every declared name for the fragment grammar, sorted; `None`
    /// when one name has declarations that differ (element fragment
    /// grammars, not supported yet).
    pub fragment: Option<Vec<ElementId>>,
    pub closed: bool,
}

impl Schema {
    pub fn rep(&self, t: SimpleTypeId) -> &Representation {
        &self.simple[t.0 as usize]
    }
    pub fn ty(&self, t: TypeId) -> &TypeDef {
        &self.types[t.0 as usize]
    }
    pub fn elem(&self, e: ElementId) -> &ElemDef {
        &self.elements[e.0 as usize]
    }
    /// A global declaration with this name.
    pub fn global_named(&self, id: NameId) -> Option<ElementId> {
        self.globals.iter().copied().find(|e| self.elem(*e).id == id)
    }
    /// A named type, by its name.
    pub fn type_named(&self, uri: &str, local: &str) -> Option<TypeId> {
        self.types
            .iter()
            .position(|t| {
                t.name.as_ref().is_some_and(|n| n.as_name().is(uri, local))
            })
            .map(|i| TypeId(i as u32))
    }
}
