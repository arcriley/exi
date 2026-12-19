// src/grammar/informed/build.rs
//
// Building a grammar set
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Checks what the builder was given and builds the grammar set.

use super::*;

impl GrammarBuilder {
    /// Checks everything (module documentation and the methods above)
    /// and builds the grammar set, with its initial string-table
    /// entries computed from every name used (element, attribute and
    /// type names, by URI, sorted).
    ///
    /// # Errors
    ///
    /// `ErrorKind::Schema` for anything the checks reject;
    /// `ErrorKind::Limit` when a count exceeds `u32::MAX − 1`.
    ///
    /// ```
    /// use exi::{OwnedName, grammar::GrammarSet};
    /// let mut b = GrammarSet::builder();
    /// b.reserve_type(None);
    /// assert_eq!(b.build().unwrap_err().kind(), exi::ErrorKind::Schema);
    /// ```
    pub fn build(self) -> Result<GrammarSet> {
        let b = self;
        let count_ok = |n: usize| n < u32::MAX as usize - 1;
        if !count_ok(b.simple.len())
            || !count_ok(b.types.len())
            || !count_ok(b.elements.len())
        {
            return Err(Error::new(
                ErrorKind::Limit,
                "more than u32::MAX - 1 definitions",
            ));
        }
        for (_, rep) in &b.simple {
            check_rep(rep, &b.simple)?;
        }
        for (_, states) in &b.types {
            if states.is_empty() {
                return Err(schema_err("a type grammar with no state 0"));
            }
            for st in states {
                check_state(st, states.len(), &b)?;
            }
        }
        let type_ok = |t: &TypeId| (t.0 as usize) < b.types.len();
        if !b.elements.iter().all(|(_, t, _)| type_ok(t))
            || !b.castable.iter().all(type_ok)
            || !b.derives.iter().all(|(s, t)| type_ok(s) && type_ok(t))
            || !b.globals.iter().all(|e| (e.0 as usize) < b.elements.len())
        {
            return Err(schema_err("unknown type or element declaration"));
        }

        let entries = b.entries()?;
        let ids = NameIds::new(&entries);
        let elements: Vec<ElemDef> = b
            .elements
            .iter()
            .map(|(n, ty, nil)| ElemDef {
                name: n.clone(),
                id: ids.name(n),
                ty: *ty,
                nillable: *nil,
            })
            .collect();
        let types: Vec<TypeDef> = (b.types.iter().enumerate())
            .map(|(i, (name, states))| {
                let states: Vec<Vec<IProd>> = minimize(states)
                    .iter()
                    .map(|st| {
                        st.iter().map(|p| ids.prod(p, &elements)).collect()
                    })
                    .collect();
                let has_at = |st: &Vec<IProd>| {
                    st.iter().any(|p| {
                        matches!(
                            p.term,
                            Terminal::AT(_)
                                | Terminal::AtUri(_)
                                | Terminal::AtAny
                        )
                    })
                };
                let content = states.iter().position(|st| !has_at(st));
                let t = TypeId(i as u32);
                TypeDef {
                    name: name.clone(),
                    content: content.unwrap_or(states.len()) as u32,
                    states,
                    castable: b.castable.contains(&t),
                    casts: b.casts(t),
                }
            })
            .collect();
        let closed =
            !types.iter().flat_map(|t| &t.states).flatten().any(|p| {
                matches!(
                    p.term,
                    Terminal::AtUri(_)
                        | Terminal::AtAny
                        | Terminal::SeUri(_)
                        | Terminal::SeAny
                )
            });

        let key = |e: &ElementId| local_first(&elements[e.0 as usize].name);
        let mut globals = b.globals.clone();
        globals.sort_by(|x, y| key(x).cmp(&key(y)));
        globals.dedup_by(|x, y| key(x) == key(y));
        let fragment = fragment_content(&elements);
        let simple = b.simple.into_iter().map(|(_, r)| r).collect();
        let schema =
            Schema { simple, types, elements, globals, fragment, closed };
        drop(ids);
        Ok(GrammarSet::new(entries, Some(schema)))
    }

    /// The initial string-table entries: every name used.
    fn entries(&self) -> Result<InitialEntries> {
        let mut ib = InitialEntries::schema();
        let names = (self.elements.iter().map(|(n, _, _)| n))
            .chain(self.simple.iter().filter_map(|(n, _)| n.as_ref()))
            .chain(self.types.iter().filter_map(|(n, _)| n.as_ref()))
            .chain(&self.extra_names);
        for n in names {
            ib = ib.local(&n.uri, &n.local);
        }
        for u in &self.extra_uris {
            ib = ib.uri(u);
        }
        for p in self.types.iter().flat_map(|(_, st)| st).flatten() {
            match p {
                Prod::At { name, .. } => ib = ib.local(&name.uri, &name.local),
                Prod::AtUri { uri, .. } | Prod::SeUri { uri, .. } => {
                    ib = ib.uri(uri)
                }
                _ => {}
            }
        }
        ib.build()
    }

    /// The named types `t` may be cast to: those reachable through
    /// `derives`, starting from `t` itself.
    pub(super) fn casts(&self, t: TypeId) -> Vec<TypeId> {
        let mut casts = Vec::new();
        let mut todo = alloc::vec![t];
        while let Some(x) = todo.pop() {
            if casts.contains(&x) {
                continue;
            }
            casts.push(x);
            todo.extend(
                self.derives
                    .iter()
                    .filter(|(_, base)| *base == x)
                    .map(|(sub, _)| *sub),
            );
        }
        casts.retain(|c| self.types[c.0 as usize].0.is_some());
        casts
    }
}

/// The elements of FragmentContent, by local name then URI, one for
/// each name; `None` when two declarations of a name differ.
fn fragment_content(elements: &[ElemDef]) -> Option<Vec<ElementId>> {
    let def = |e: &ElementId| &elements[e.0 as usize];
    let mut all: Vec<ElementId> =
        (0..elements.len() as u32).map(ElementId).collect();
    all.sort_by(|x, y| {
        local_first(&def(x).name).cmp(&local_first(&def(y).name))
    });
    let mut out: Vec<ElementId> = Vec::new();
    for e in all {
        match out.last().map(def) {
            Some(p) if p.name == def(&e).name => {
                if (p.ty, p.nillable) != (def(&e).ty, def(&e).nillable) {
                    return None;
                }
            }
            _ => out.push(e),
        }
    }
    Some(out)
}

type Ids<'a> = hashbrown::HashMap<&'a str, u32, rustc_hash::FxBuildHasher>;

/// The string-table numbers of the names used.
struct NameIds<'a> {
    pub(super) uris: Ids<'a>,
    pub(super) locals: Vec<Ids<'a>>,
}

impl<'a> NameIds<'a> {
    pub(super) fn new(entries: &'a InitialEntries) -> Self {
        let number = |names: Vec<&'a str>| -> Ids<'a> {
            (0..).zip(names).map(|(id, name)| (name, id)).collect()
        };
        let uris = entries.uris();
        let locals = (0..uris.len() as u32)
            .map(|u| number(entries.locals(u)))
            .collect();
        NameIds { uris: number(uris), locals }
    }

    pub(super) fn uri(&self, uri: &str) -> u32 {
        self.uris[uri]
    }

    pub(super) fn name(&self, n: &OwnedName) -> NameId {
        let uri = self.uri(&n.uri);
        NameId { uri, local: self.locals[uri as usize][&*n.local] }
    }

    /// The built form of a production.
    fn prod(&self, p: &Prod, elements: &[ElemDef]) -> IProd {
        let (term, ty, elem) = match p {
            Prod::At { name, ty, .. } => {
                (Terminal::AT(self.name(name)), Some(*ty), None)
            }
            Prod::AtUri { uri, .. } => {
                (Terminal::AtUri(self.uri(uri)), None, None)
            }
            Prod::AtAny { .. } => (Terminal::AtAny, None, None),
            Prod::Se { element, .. } => {
                let id = elements[element.0 as usize].id;
                (Terminal::SE(id), None, Some(*element))
            }
            Prod::SeUri { uri, .. } => {
                (Terminal::SeUri(self.uri(uri)), None, None)
            }
            Prod::SeAny { .. } => (Terminal::SeAny, None, None),
            Prod::EE => (Terminal::EE, None, None),
            Prod::Ch { ty, .. } => (Terminal::CH, Some(*ty), None),
        };
        IProd { term, next: p.next().unwrap_or(0), ty, elem }
    }
}
