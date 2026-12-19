// src/dom/learn/build.rs
//
// Grammars of a learned schema
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Builds EXI grammars from the plan.

use super::*;

impl Learner {
    /// The grammars of the learned schema, for strict streams of
    /// documents like the examples. They are the grammars the XSD
    /// compiler makes from [`schemas`](Self::schemas), built without
    /// reading that text.
    ///
    /// ```
    /// use exi::dom::learn::Learner;
    /// let mut learned = Learner::new();
    /// learned.xml(br#"<temperature xmlns="urn:sensor">21</temperature>"#)?;
    /// learned.xml(br#"<alarm xmlns="urn:alarm">true</alarm>"#)?;
    /// let grammars = learned.grammars()?;
    /// assert!(grammars.name_id("urn:sensor", "temperature").is_some());
    /// assert!(grammars.name_id("urn:alarm", "alarm").is_some());
    /// # Ok::<(), exi::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// `ErrorKind::State` when no document has been learned, and the
    /// errors of building grammars (a content model with too many
    /// states).
    pub fn grammars(&self) -> Result<GrammarSet> {
        let plan = self.plan();
        if plan.is_empty() {
            return Err(Error::new(
                ErrorKind::State,
                "no document has been learned",
            ));
        }
        let mut b = GrammarSet::builder();
        let base = Builtins::new(&mut b);
        // Named simple types and their type grammars, derived from
        // their built-in bases as the XSD compiler derives them.
        let mut named: BTreeMap<(&str, &str), (SimpleTypeId, TypeId)> =
            BTreeMap::new();
        for d in &plan {
            for t in &d.types {
                let base_st = base.simple[t.base];
                let mut info = base.info[base_st.0 as usize].clone();
                match &t.facets {
                    Facets::Range(lo, hi) => {
                        if info.prim == Prim::Integer {
                            let (lo, hi) = (*lo as i128, *hi as i128);
                            info.min =
                                Some(info.min.map_or(lo, |m| m.max(lo)));
                            info.max =
                                Some(info.max.map_or(hi, |m| m.min(hi)));
                        }
                        info.rep = rep_for(&info);
                    }
                    Facets::Enumeration(values) => {
                        info.rep = Representation::Enumeration {
                            values: values
                                .iter()
                                .map(|v| v.as_str().into())
                                .collect(),
                            base: base_st,
                        };
                        info.enum_base = Some(base_st);
                    }
                }
                let name = OwnedName::new(&d.ns, &t.name);
                let st = b.simple_type(Some(name.clone()), info.rep);
                let ty = b.reserve_type(Some(name));
                b.set_states(ty, simple_states(st));
                b.derives(ty, base.types[t.base]);
                named.insert((&d.ns, &t.name), (st, ty));
            }
        }
        let simple = |ns: &str, r: &TypeRef| match r {
            TypeRef::Builtin(n) => (base.simple[n], base.types[n]),
            TypeRef::Named(n) => named[&(ns, n.as_str())],
        };
        let mut global_attrs: BTreeMap<(&str, &str), SimpleTypeId> =
            BTreeMap::new();
        for d in &plan {
            for (l, r) in &d.attributes {
                b.name(OwnedName::new(&d.ns, l));
                global_attrs.insert((&d.ns, l), simple(&d.ns, r).0);
            }
            b.uri(&d.ns);
        }
        // Elements first, since content models refer to them; then the
        // states of their anonymous types.
        let mut elements: BTreeMap<(&str, &str), ElementId> = BTreeMap::new();
        let mut complex: Vec<(&str, TypeId, &Body)> = Vec::new();
        for d in &plan {
            for e in &d.elements {
                let ty = match &e.body {
                    Body::Simple(r) => simple(&d.ns, r).1,
                    Body::Complex { .. } => {
                        let ty = b.reserve_type(None);
                        complex.push((&d.ns, ty, &e.body));
                        ty
                    }
                };
                let id =
                    b.element(OwnedName::new(&d.ns, &e.local), ty, e.nillable);
                b.global(id);
                elements.insert((&d.ns, &e.local), id);
            }
        }
        for (ns, ty, body) in complex {
            let Body::Complex { mixed, attrs, content } = body else {
                continue;
            };
            let attrs = attrs
                .iter()
                .map(|a| AttrUse {
                    name: OwnedName::new(&a.uri, &a.local),
                    ty: match &a.ty {
                        Some(r) => simple(ns, r).0,
                        None => {
                            global_attrs[&(a.uri.as_str(), a.local.as_str())]
                        }
                    },
                    required: a.required,
                })
                .collect();
            let elem = |c: &ChildDecl, min: u64, max: Option<u64>| Particle {
                term: Term::Elem(alloc::vec![(
                    elements[&(c.uri.as_str(), c.local.as_str())],
                    OwnedName::new(&c.uri, &c.local),
                )]),
                min,
                max,
            };
            let (content, mixed) = match content {
                ContentDecl::Simple(r) => {
                    (Content::Simple(simple(ns, r).0), false)
                }
                ContentDecl::Empty => (Content::Empty, *mixed),
                ContentDecl::Sequence(items) => (
                    Content::Model(Particle {
                        term: Term::Seq(
                            items
                                .iter()
                                .map(|c| {
                                    let max =
                                        if c.repeats { None } else { Some(1) };
                                    elem(c, u64::from(!c.optional), max)
                                })
                                .collect(),
                        ),
                        min: 1,
                        max: Some(1),
                    }),
                    *mixed,
                ),
                ContentDecl::Choice(items) => (
                    Content::Model(Particle {
                        term: Term::Choice(
                            items
                                .iter()
                                .map(|c| elem(c, 1, Some(1)))
                                .collect(),
                        ),
                        min: 0,
                        max: None,
                    }),
                    *mixed,
                ),
            };
            let parts = Parts { attrs, wild: None, content, mixed };
            b.set_states(ty, assemble(&parts, base.string, MAX_STATES)?);
        }
        b.build()
    }
}
