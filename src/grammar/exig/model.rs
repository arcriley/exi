// src/grammar/exig/model.rs
//
// Grammar sets as builder input
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! The model: a grammar set as builder input, in canonical order.

use super::*;

/// A type grammar as the builder takes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TypeModel {
    pub name: Option<OwnedName>,
    pub castable: bool,
    /// Named types other than this one that xsi:type may name for it.
    pub casts: Vec<u32>,
    pub states: Vec<Vec<Prod>>,
}

/// A grammar set as builder input. From a set, its parts are in
/// canonical order.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(crate) struct Model {
    /// Initial string table entries beyond the fixed ones: URI and its
    /// local names.
    pub strings: Vec<(String, Vec<String>)>,
    pub simple: Vec<Representation>,
    pub types: Vec<TypeModel>,
    pub elements: Vec<(OwnedName, u32, bool)>,
    pub globals: Vec<u32>,
}

impl Model {
    /// The canonical model of a schema-informed set (the order in
    /// `schemas/exig-1.xsd`).
    pub(crate) fn from_set(set: &GrammarSet) -> Result<Model> {
        let s = set.schema.as_ref().ok_or_else(|| {
            Error::new(
                ErrorKind::Arg,
                "schema-less grammars have no .exig form",
            )
        })?;
        let entries = &set.entries;
        let (w, globals) = Walk::of(s);
        let strings = added_strings(entries)?;
        let mut m = Model { strings, ..Model::default() };
        for &old in &w.simple.order {
            m.simple.push(match &s.simple[old] {
                Representation::List(i) => {
                    Representation::List(w.simple_id(*i))
                }
                Representation::Enumeration { values, base } => {
                    Representation::Enumeration {
                        values: values.clone(),
                        base: w.simple_id(*base),
                    }
                }
                r => r.clone(),
            });
        }
        for &old in &w.types.order {
            let td = &s.types[old];
            let states = order_states(&td.states, entries, &w);
            let mut casts: Vec<u32> = td
                .casts
                .iter()
                .filter(|c| c.0 as usize != old)
                .map(|c| w.types.get(c.0))
                .collect();
            casts.sort();
            m.types.push(TypeModel {
                name: td.name.clone(),
                castable: td.castable,
                casts,
                states,
            });
        }
        for &old in &w.elements.order {
            let e = &s.elements[old];
            m.elements.push((e.name.clone(), w.types.get(e.ty.0), e.nillable));
        }
        m.globals = globals.iter().map(|g| w.elements.get(g.0)).collect();
        Ok(m)
    }

    /// The grammar set: the builder checks everything.
    pub(crate) fn build(&self) -> Result<GrammarSet> {
        let mut b = GrammarSet::builder();
        for r in &self.simple {
            b.simple_type(None, r.clone());
        }
        for t in &self.types {
            b.reserve_type(t.name.clone());
        }
        let n = self.types.len() as u32;
        for (i, t) in self.types.iter().enumerate() {
            let me = TypeId(i as u32);
            b.set_states(me, t.states.clone());
            if t.castable {
                b.castable(me);
            }
            for &c in &t.casts {
                if c >= n {
                    return Err(schema_err(
                        "a cast to a type that does not exist",
                    ));
                }
                b.derives(TypeId(c), me);
            }
        }
        for (name, ty, nillable) in &self.elements {
            b.element(name.clone(), TypeId(*ty), *nillable);
        }
        for g in &self.globals {
            b.global(ElementId(*g));
        }
        for (u, locals) in &self.strings {
            b.uri(u);
            for l in locals {
                b.name(OwnedName::new(u, l));
            }
        }
        b.build()
    }
}

/// The string table entries beyond the ones every schema-informed
/// stream has.
fn added_strings(
    entries: &InitialEntries,
) -> Result<Vec<(String, Vec<String>)>> {
    let fixed = InitialEntries::schema().build()?;
    let mut out = Vec::new();
    for (u, uri) in entries.uris().iter().enumerate() {
        let known = fixed.uris().iter().position(|x| x == uri);
        let locals: Vec<String> = entries
            .locals(u as u32)
            .iter()
            .filter(|l| {
                known.is_none_or(|k| !fixed.locals(k as u32).contains(l))
            })
            .map(|l| l.to_string())
            .collect();
        if known.is_none() || !locals.is_empty() {
            out.push((uri.to_string(), locals));
        }
    }
    Ok(out)
}

/// A type's states in canonical order, as the builder takes them.
fn order_states(
    states: &[Vec<IProd>],
    entries: &InitialEntries,
    w: &Walk,
) -> Vec<Vec<Prod>> {
    let order = state_order(states);
    let uri = |u: u32| Box::from(entries.uris()[u as usize]);
    let prod = |p: &IProd| {
        let next = order.get(p.next);
        let ty = || w.simple_id(p.ty.expect("typed"));
        match p.term {
            Terminal::AT(id) => {
                let local = entries.locals(id.uri)[id.local as usize];
                let name =
                    OwnedName::new(entries.uris()[id.uri as usize], local);
                Prod::At { name, ty: ty(), next }
            }
            Terminal::AtUri(u) => Prod::AtUri { uri: uri(u), next },
            Terminal::AtAny => Prod::AtAny { next },
            Terminal::SE(_) => {
                let e = p.elem.expect("element").0;
                Prod::Se { element: ElementId(w.elements.get(e)), next }
            }
            Terminal::SeUri(u) => Prod::SeUri { uri: uri(u), next },
            Terminal::SeAny => Prod::SeAny { next },
            Terminal::CH => Prod::Ch { ty: ty(), next },
            _ => Prod::EE,
        }
    };
    let in_order = order.order.iter().map(|&st| &states[st]);
    in_order.map(|st| st.iter().map(prod).collect()).collect()
}
