// src/grammar/exig/encode.rs
//
// Models to documents
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Makes the document that describes a model.

use super::*;

impl Doc {
    /// The document form of a model in canonical order.
    pub(super) fn from_model(m: &Model) -> Result<Doc> {
        let names = Names::new(&m.strings)?;
        let bi = builtins()?;
        let (nb, ns) = (bi.types.len(), bi.simple.len());
        let casts: Vec<Vec<u32>> =
            m.types.iter().map(|t| t.casts.clone()).collect();
        let base = bases(&casts, &m.types)?;
        let builtin = m.types.len() >= nb
            && m.simple.len() >= ns
            && m.simple[..ns] == bi.simple[..]
            && (0..nb).all(|i| {
                let t = &m.types[i];
                t.name == bi.types[i].name
                    && t.castable == bi.types[i].castable
                    && t.states == bi.types[i].states
                    && t.casts
                        .iter()
                        .copied()
                        .filter(|&c| (c as usize) < nb)
                        .collect::<Vec<_>>()
                        == bi.casts[i]
            });
        let (t0, s0) = if builtin { (nb, ns) } else { (0, 0) };
        let mut d = Doc {
            builtin_types: builtin,
            strings: m.strings.clone(),
            simple: m.simple[s0..].to_vec(),
            ..Doc::default()
        };

        // Shapes, and the attribute pool: a type whose uses are not in
        // pool order is written state by state.
        let mut shapes: Vec<Shape> =
            m.types[t0..].iter().map(|t| shape(&t.states)).collect();
        let use_of = |a: &(OwnedName, SimpleTypeId, bool)| -> Result<AttrUse> {
            let (uri, local) = names.name(&a.0)?;
            Ok(AttrUse { uri, local, ty: a.1.0, required: a.2 })
        };
        let pool = |shapes: &[Shape]| -> Result<Vec<AttrUse>> {
            let mut pool: Vec<AttrUse> = Vec::new();
            for a in shapes.iter().flat_map(|s| s.attrs.iter()) {
                let u = use_of(a)?;
                if !pool.contains(&u) {
                    pool.push(u);
                }
            }
            pool.sort_by(|a, b| {
                (names.key(a.uri, a.local), a.ty, a.required).cmp(&(
                    names.key(b.uri, b.local),
                    b.ty,
                    b.required,
                ))
            });
            Ok(pool)
        };
        let numbers = |pool: &[AttrUse], s: &Shape| -> Result<Vec<u32>> {
            s.attrs
                .iter()
                .map(|a| {
                    let u = use_of(a)?;
                    Ok(pool.iter().position(|x| *x == u).expect("pooled")
                        as u32)
                })
                .collect()
        };
        let p = pool(&shapes)?;
        for (i, s) in shapes.iter_mut().enumerate() {
            let ns = numbers(&p, s)?;
            if ns.windows(2).any(|w| w[0] >= w[1]) {
                *s = Shape::explicit(&m.types[t0 + i].states);
            }
        }
        d.pool = pool(&shapes)?;
        let lists: Vec<Vec<u32>> = shapes
            .iter()
            .map(|s| numbers(&d.pool, s))
            .collect::<Result<_>>()?;
        // The shared set: the uses the most types have, when that pays.
        let mut count = alloc::vec![0usize; d.pool.len()];
        for l in &lists {
            for &u in l {
                count[u as usize] += 1;
            }
        }
        let top = count.iter().copied().max().unwrap_or(0);
        let shared: Vec<u32> = (0..count.len() as u32)
            .filter(|&u| count[u as usize] == top)
            .collect();
        if top >= 3 && shared.len() >= 2 {
            d.shared = Some(shared);
        }

        for (i, (s, l)) in shapes.iter().zip(&lists).enumerate() {
            let t = &m.types[t0 + i];
            let attrs = if l.is_empty() {
                None
            } else {
                match &d.shared {
                    Some(sh) if sh.iter().all(|u| l.contains(u)) => Some((
                        true,
                        l.iter()
                            .copied()
                            .filter(|u| !sh.contains(u))
                            .collect(),
                    )),
                    _ => Some((false, l.clone())),
                }
            };
            let wild = s
                .wild
                .iter()
                .map(|w| w.as_deref().map(|u| names.uri(u)).transpose())
                .collect::<Result<_>>()?;
            let content = d.content(&s.content, &names)?;
            d.types.push(DType {
                name: t.name.as_ref().map(|n| names.name(n)).transpose()?,
                castable: t.castable,
                base: base[t0 + i],
                attrs,
                wild,
                content,
            });
        }
        for (name, ty, nil) in &m.elements {
            let (u, l) = names.name(name)?;
            d.elements.push((u, l, *ty, *nil));
        }
        let order = global_order(&m.elements);
        if !m.globals.is_empty() && m.globals == order {
            d.all_global = true;
        } else {
            d.globals = m.globals.clone();
        }
        Ok(d)
    }

    /// Content states as written: element sets, `next` left out for the
    /// state itself, and the empty and scalar forms.
    pub(super) fn content(
        &mut self,
        states: &[Vec<Prod>],
        names: &Names,
    ) -> Result<DContent> {
        match states {
            [s] if *s == [Prod::EE] => return Ok(DContent::Empty),
            [a, b] if *b == [Prod::EE] => {
                if let [Prod::Ch { ty, next: 1 }] = a[..] {
                    return Ok(DContent::Scalar(ty.0));
                }
            }
            _ => {}
        }
        let mut out = Vec::with_capacity(states.len());
        for (si, st) in states.iter().enumerate() {
            let nx = |n: u32| (n as usize != si).then_some(n);
            let mut ps = Vec::new();
            let mut i = 0;
            while i < st.len() {
                if let Prod::Se { next, .. } = st[i] {
                    let mut j = i;
                    while j < st.len()
                        && matches!(st[j], Prod::Se { next: n, .. } if n == next)
                    {
                        j += 1;
                    }
                    if j - i >= 3 {
                        let set: Vec<u32> = st[i..j]
                            .iter()
                            .map(|p| match p {
                                Prod::Se { element, .. } => element.0,
                                _ => unreachable!(),
                            })
                            .collect();
                        let n = match self.sets.iter().position(|s| *s == set)
                        {
                            Some(n) => n,
                            None => {
                                self.sets.push(set);
                                self.sets.len() - 1
                            }
                        };
                        ps.push(DProd::SeSet {
                            set: n as u32,
                            next: nx(next),
                        });
                        i = j;
                        continue;
                    }
                }
                ps.push(match &st[i] {
                    Prod::Se { element, next } => {
                        DProd::Se { element: element.0, next: nx(*next) }
                    }
                    Prod::SeUri { uri, next } => {
                        DProd::SeUri { uri: names.uri(uri)?, next: nx(*next) }
                    }
                    Prod::SeAny { next } => DProd::SeAny { next: nx(*next) },
                    Prod::EE => DProd::EE,
                    Prod::Ch { ty, next } => {
                        DProd::Ch { ty: ty.0, next: nx(*next) }
                    }
                    Prod::At { name, ty, next } => {
                        let (uri, local) = names.name(name)?;
                        DProd::At { uri, local, ty: ty.0, next: nx(*next) }
                    }
                    Prod::AtUri { uri, next } => {
                        DProd::AtUri { uri: names.uri(uri)?, next: nx(*next) }
                    }
                    Prod::AtAny { next } => DProd::AtAny { next: nx(*next) },
                });
                i += 1;
            }
            out.push(ps);
        }
        Ok(DContent::States(out))
    }
}
