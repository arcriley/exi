// src/grammar/exig/decode.rs
//
// Documents to models
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Makes the model a document describes.

use super::*;

/// Most productions an `.exig` may expand to, over all its types.
const MAX_PRODUCTIONS: usize = 1 << 24;

impl Doc {
    /// The model this document describes; [`Model::build`] checks it.
    pub(super) fn to_model(&self) -> Result<Model> {
        let names = Names::new(&self.strings)?;
        let mut m =
            Model { strings: self.strings.clone(), ..Model::default() };
        let mut base = if self.builtin_types {
            let bi = builtins()?;
            m.simple = bi.simple;
            m.types = bi.types;
            bi.base
        } else {
            Vec::new()
        };
        m.simple.extend(self.simple.iter().cloned());
        let shared = self.shared.as_deref().unwrap_or(&[]);
        // Productions so far, against `MAX_PRODUCTIONS`.
        let mut total = 0usize;
        for t in &self.types {
            let mut uses: Vec<u32> = match &t.attrs {
                None => Vec::new(),
                Some((with_set, own)) => {
                    if *with_set && self.shared.is_none() {
                        return Err(schema_err(
                            "a type uses an attribute set that is not given",
                        ));
                    }
                    let mut l = own.clone();
                    if *with_set {
                        l.extend_from_slice(shared);
                    }
                    l
                }
            };
            uses.sort_unstable();
            if uses.windows(2).any(|w| w[0] == w[1]) {
                return Err(schema_err("an attribute use given twice"));
            }
            let attrs = uses
                .iter()
                .map(|&u| {
                    let a = self.pool.get(u as usize).ok_or_else(|| {
                        schema_err("an attribute use that does not exist")
                    })?;
                    Ok((
                        names.get(a.uri, a.local)?,
                        SimpleTypeId(a.ty),
                        a.required,
                    ))
                })
                .collect::<Result<_>>()?;
            let wild = t
                .wild
                .iter()
                .map(|w| {
                    w.map(|u| names.uri_str(u).map(Box::from)).transpose()
                })
                .collect::<Result<_>>()?;
            let content = match &t.content {
                DContent::Empty => alloc::vec![alloc::vec![Prod::EE]],
                DContent::Scalar(ty) => simple_states(SimpleTypeId(*ty)),
                DContent::States(ss) => self.states(ss, &names, &mut total)?,
            };
            let states = expand(&Shape { attrs, wild, content })?;
            count(&mut total, states.iter().map(Vec::len).sum())?;
            m.types.push(TypeModel {
                name: t.name.map(|(u, l)| names.get(u, l)).transpose()?,
                castable: t.castable,
                casts: Vec::new(),
                states,
            });
            base.push(t.base);
        }
        for (i, b) in base.iter().enumerate() {
            if b.is_some() && m.types[i].name.is_none() {
                return Err(schema_err("an anonymous type with a base"));
            }
        }
        for (t, casts) in m.types.iter_mut().zip(descendants(&base)?) {
            t.casts = casts;
        }
        for &(u, l, ty, nil) in &self.elements {
            m.elements.push((names.get(u, l)?, ty, nil));
        }
        m.globals = if self.all_global {
            global_order(&m.elements)
        } else {
            self.globals.clone()
        };
        Ok(m)
    }

    /// Content states from their written form: the reverse of
    /// [`content`](Self::content).
    pub(super) fn states(
        &self,
        states: &[Vec<DProd>],
        names: &Names,
        total: &mut usize,
    ) -> Result<Vec<Vec<Prod>>> {
        let mut out = Vec::with_capacity(states.len());
        for (si, st) in states.iter().enumerate() {
            let nx = |n: Option<u32>| n.unwrap_or(si as u32);
            let mut ps = Vec::new();
            for p in st {
                match p {
                    DProd::SeSet { set, next } => {
                        let set =
                            self.sets.get(*set as usize).ok_or_else(|| {
                                schema_err(
                                    "an element set that does not exist",
                                )
                            })?;
                        count(total, set.len())?;
                        ps.extend(set.iter().map(|&e| Prod::Se {
                            element: ElementId(e),
                            next: nx(*next),
                        }));
                    }
                    DProd::Se { element, next } => ps.push(Prod::Se {
                        element: ElementId(*element),
                        next: nx(*next),
                    }),
                    DProd::SeUri { uri, next } => ps.push(Prod::SeUri {
                        uri: names.uri_str(*uri)?.into(),
                        next: nx(*next),
                    }),
                    DProd::SeAny { next } => {
                        ps.push(Prod::SeAny { next: nx(*next) })
                    }
                    DProd::EE => ps.push(Prod::EE),
                    DProd::Ch { ty, next } => ps.push(Prod::Ch {
                        ty: SimpleTypeId(*ty),
                        next: nx(*next),
                    }),
                    DProd::At { uri, local, ty, next } => ps.push(Prod::At {
                        name: names.get(*uri, *local)?,
                        ty: SimpleTypeId(*ty),
                        next: nx(*next),
                    }),
                    DProd::AtUri { uri, next } => ps.push(Prod::AtUri {
                        uri: names.uri_str(*uri)?.into(),
                        next: nx(*next),
                    }),
                    DProd::AtAny { next } => {
                        ps.push(Prod::AtAny { next: nx(*next) })
                    }
                }
            }
            out.push(ps);
        }
        Ok(out)
    }
}

/// Adds `n` productions to `total`, or fails with `ErrorKind::Limit`.
pub(super) fn count(total: &mut usize, n: usize) -> Result<()> {
    *total += n;
    if *total > MAX_PRODUCTIONS {
        return Err(Error::new(
            ErrorKind::Limit,
            "an .exig with too many productions",
        ));
    }
    Ok(())
}
