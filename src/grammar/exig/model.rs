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
        let name_of = |id: crate::NameId| -> OwnedName {
            OwnedName::new(
                entries.uris()[id.uri as usize],
                entries.locals(id.uri)[id.local as usize],
            )
        };
        let mut w = Walk {
            types: Numbered::new(s.types.len()),
            elements: Numbered::new(s.elements.len()),
            simple: Numbered::new(s.simple.len()),
            walked: alloc::vec![false; s.types.len()],
        };
        // Named types first: the XML Schema built-in types by local
        // name, then the others by URI then local name.
        let mut named: Vec<usize> = (0..s.types.len())
            .filter(|&i| s.types[i].name.is_some())
            .collect();
        named.sort_by_key(|&i| {
            let n = s.types[i].name.as_ref().expect("named");
            (&*n.uri != XS, &*n.uri, &*n.local)
        });
        for &t in &named {
            w.types.add(t);
        }
        // Then a depth-first walk from the built-in types (so their
        // simple types come first too), the globals, then the other
        // named types.
        for &t in &named {
            if s.types[t].name.as_ref().is_some_and(|n| &*n.uri == XS) {
                w.ty(s, t);
            }
        }
        let mut globals: Vec<ElementId> = s.globals.clone();
        globals.sort_by_key(|g| local_first(&s.elem(*g).name));
        for g in &globals {
            w.element(s, g.0 as usize);
        }
        for &t in &named {
            w.ty(s, t);
        }
        // Elements no walk reaches still name FragmentContent entries.
        for e in 0..s.elements.len() {
            w.element(s, e);
        }

        let mut m = Model::default();
        let fixed = InitialEntries::schema().build()?;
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
                m.strings.push((uri.to_string(), locals));
            }
        }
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
            let order = state_order(&td.states);
            let mut states = Vec::with_capacity(order.order.len());
            for &st in &order.order {
                let prods = td.states[st]
                    .iter()
                    .map(|p| {
                        let next = order.get(p.next);
                        let ty = || w.simple_id(p.ty.expect("typed"));
                        match p.term {
                            Terminal::AT(id) => {
                                Prod::At { name: name_of(id), ty: ty(), next }
                            }
                            Terminal::AtUri(u) => Prod::AtUri {
                                uri: entries.uris()[u as usize].into(),
                                next,
                            },
                            Terminal::AtAny => Prod::AtAny { next },
                            Terminal::SE(_) => Prod::Se {
                                element: ElementId(
                                    w.elements.get(p.elem.expect("element").0),
                                ),
                                next,
                            },
                            Terminal::SeUri(u) => Prod::SeUri {
                                uri: entries.uris()[u as usize].into(),
                                next,
                            },
                            Terminal::SeAny => Prod::SeAny { next },
                            Terminal::CH => Prod::Ch { ty: ty(), next },
                            _ => Prod::EE,
                        }
                    })
                    .collect();
                states.push(prods);
            }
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
