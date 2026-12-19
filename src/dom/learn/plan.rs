// src/dom/learn/plan.rs
//
// The declarations of a learned schema
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! The plan: the declarations of each schema document, which the XSD
//! text and the grammars are both written from.

use super::*;

impl Learner {
    /// The declarations of each schema document, the first one for the
    /// first document element's namespace.
    pub(super) fn plan(&self) -> Vec<Decls> {
        let order = self.namespace_order();
        let prefix = self.prefix_map(&order);
        order
            .iter()
            .enumerate()
            .map(|(i, ns)| {
                let location = if i == 0 {
                    "schema.xsd".into()
                } else if ns.is_empty() {
                    "schema-none.xsd".into()
                } else {
                    format!("schema-{}.xsd", prefix[ns])
                };
                let mut d = Decls {
                    ns: ns.clone(),
                    prefix: prefix.get(ns).cloned(),
                    location,
                    refs: BTreeSet::new(),
                    types: Vec::new(),
                    elements: Vec::new(),
                    attributes: Vec::new(),
                };
                let mut elems: Vec<&ElemStats> =
                    self.elements.iter().filter(|e| e.uri == *ns).collect();
                elems.sort_by(|a, b| a.local.cmp(&b.local));
                for e in elems {
                    let decl = self.element_decl(e, &mut d);
                    d.elements.push(decl);
                }
                for ((u, l), v) in &self.globals {
                    if u == ns {
                        let ty =
                            d.simple(self.simple(v), &format!("{l}-value"));
                        d.attributes.push((l.clone(), ty));
                    }
                }
                // Every namespace referred to, this one included.
                d.refs.insert(ns.clone());
                d
            })
            .collect()
    }

    fn element_decl(&self, e: &ElemStats, d: &mut Decls) -> ElemDecl {
        let children = e.with_children > 0;
        let text_only = !children && e.text_seen;
        let mixed = children && (e.mixed || e.text_seen);
        let mut attrs: Vec<&AttrStats> = e.attrs.iter().collect();
        attrs.sort_by(|a, b| (&a.local, &a.uri).cmp(&(&b.local, &b.uri)));
        let value = format!("{}-value", e.local);
        if text_only && attrs.is_empty() {
            return ElemDecl {
                local: e.local.clone(),
                nillable: e.nillable,
                body: Body::Simple(d.simple(self.simple(&e.text), &value)),
            };
        }
        let attrs = attrs
            .iter()
            .map(|a| {
                let ty = if a.uri.is_empty() {
                    let name = format!("{}-{}", e.local, a.local);
                    Some(d.simple(self.simple(&a.values), &name))
                } else {
                    d.refs.insert(a.uri.clone());
                    None
                };
                AttrDecl {
                    uri: a.uri.clone(),
                    local: a.local.clone(),
                    ty,
                    required: a.count == e.count,
                }
            })
            .collect();
        let content = if text_only {
            ContentDecl::Simple(d.simple(self.simple(&e.text), &value))
        } else if children {
            let m = &e.model;
            // Name order, so the examples' order does not matter.
            let mut names = m.names.clone();
            names.sort_by_key(|&c| {
                (&self.elements[c].local, &self.elements[c].uri)
            });
            let order =
                if m.sequence { topo(&names, &m.before) } else { None };
            let sequence = order.is_some();
            let items = order
                .unwrap_or(names)
                .into_iter()
                .map(|c| {
                    let ce = &self.elements[c];
                    d.refs.insert(ce.uri.clone());
                    ChildDecl {
                        uri: ce.uri.clone(),
                        local: ce.local.clone(),
                        optional: m.present.get(&c).copied().unwrap_or(0)
                            < e.count - e.nilled,
                        repeats: m.repeats.contains(&c),
                    }
                })
                .collect();
            if sequence {
                ContentDecl::Sequence(items)
            } else {
                ContentDecl::Choice(items)
            }
        } else {
            ContentDecl::Empty
        };
        ElemDecl {
            local: e.local.clone(),
            nillable: e.nillable,
            body: Body::Complex { mixed, attrs, content },
        }
    }

    fn namespace_order(&self) -> Vec<String> {
        // Namespaces: of elements and of global attributes.
        let mut spaces: BTreeSet<String> =
            self.elements.iter().map(|e| e.uri.clone()).collect();
        spaces.extend(self.globals.keys().map(|(u, _)| u.clone()));
        let mut order: Vec<String> = Vec::new();
        if let Some(f) = &self.first_root {
            order.push(f.clone());
        }
        order.extend(
            spaces.into_iter().filter(|s| Some(s) != self.first_root.as_ref()),
        );
        order
    }

    /// The prefix of each namespace in the schema documents: the
    /// examples' prefix where it is free and usable, else `ns1`, `ns2`,
    /// …
    fn prefix_map(&self, order: &[String]) -> BTreeMap<String, String> {
        let mut prefix = BTreeMap::new();
        prefix.insert(XML_NS.to_string(), "xml".to_string());
        let mut used: BTreeSet<String> = ["xs", "xml", "xmlns", "xsi"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        // The non-primary no-namespace document uses schema-none.xsd.
        if order.iter().skip(1).any(String::is_empty) {
            used.insert("none".into());
        }
        let mut k = 1;
        for ns in order {
            if ns.is_empty() || ns == XML_NS {
                continue;
            }
            let p = match self.prefixes.get(ns) {
                Some(p)
                    if !p.is_empty()
                        && crate::xml::chars::is_ncname(p)
                        && !used.contains(p) =>
                {
                    p.clone()
                }
                _ => loop {
                    let p = format!("ns{k}");
                    k += 1;
                    if !used.contains(&p) {
                        break p;
                    }
                },
            };
            used.insert(p.clone());
            prefix.insert(ns.clone(), p);
        }
        prefix
    }

    pub(super) fn simple(&self, v: &Values) -> Simple {
        if v.count == 0 {
            return Simple::Builtin("string");
        }
        let exact = self.fit == Fit::Exact;
        if v.fits & BOOL != 0 {
            return Simple::Builtin("boolean");
        }
        if v.fits & INT != 0 {
            return match v.range {
                Some((lo, hi)) if exact => Simple::Range(
                    if lo >= 0 { "nonNegativeInteger" } else { "integer" },
                    lo,
                    hi,
                ),
                Some((lo, hi)) if lo >= 0 => {
                    Simple::Builtin(if hi <= u32::MAX as i64 {
                        "unsignedInt"
                    } else {
                        "unsignedLong"
                    })
                }
                Some((lo, hi)) => Simple::Builtin(
                    if lo >= i32::MIN as i64 && hi <= i32::MAX as i64 {
                        "int"
                    } else {
                        "long"
                    },
                ),
                None if !v.negative => Simple::Builtin("nonNegativeInteger"),
                None => Simple::Builtin("integer"),
            };
        }
        for (bit, name) in [
            (DECIMAL, "decimal"),
            (DOUBLE, "double"),
            (DATETIME, "dateTime"),
            (DATE, "date"),
            (TIME, "time"),
        ] {
            if v.fits & bit != 0 {
                return Simple::Builtin(name);
            }
        }
        if exact
            && !v.many
            && !v.distinct.is_empty()
            && v.count >= 2 * v.distinct.len() as u64
        {
            return Simple::Enumeration(v.distinct.iter().cloned().collect());
        }
        Simple::Builtin("string")
    }
}

/// The child names in an order every instance follows, ties broken by
/// their order in `names`; `None` when the instances disagree.
fn topo(
    names: &[usize],
    before: &BTreeSet<(usize, usize)>,
) -> Option<Vec<usize>> {
    // Kahn's algorithm, the ready names taken in `names` order.
    let rank: BTreeMap<usize, usize> =
        names.iter().enumerate().map(|(i, &n)| (n, i)).collect();
    let mut preds = vec![0usize; names.len()];
    for (_, b) in before {
        preds[rank[b]] += 1;
    }
    let mut ready: BTreeSet<usize> =
        (0..names.len()).filter(|&i| preds[i] == 0).collect();
    let mut out = Vec::with_capacity(names.len());
    while let Some(i) = ready.pop_first() {
        let n = names[i];
        out.push(n);
        for (_, b) in before.range((n, 0)..=(n, usize::MAX)) {
            let j = rank[b];
            preds[j] -= 1;
            if preds[j] == 0 {
                ready.insert(j);
            }
        }
    }
    (out.len() == names.len()).then_some(out)
}
