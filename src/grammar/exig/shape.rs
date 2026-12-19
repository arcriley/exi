// src/grammar/exig/shape.rs
//
// Type grammars as attribute uses and content
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! A type grammar as attribute uses, wildcards and content states.

use super::*;

fn is_at(p: &Prod) -> bool {
    matches!(p, Prod::At { .. } | Prod::AtUri { .. } | Prod::AtAny { .. })
}

fn is_wild(p: &Prod) -> bool {
    matches!(p, Prod::AtUri { .. } | Prod::AtAny { .. })
}

/// A type grammar as attribute uses, wildcards and content states.
#[derive(Clone)]
pub(super) struct Shape {
    pub(super) attrs: Vec<(OwnedName, SimpleTypeId, bool)>,
    pub(super) wild: Vec<Option<Box<str>>>,
    /// Content states; `next` numbers content states.
    pub(super) content: Vec<Vec<Prod>>,
}

impl Shape {
    /// Every state as content.
    pub(super) fn explicit(states: &[Vec<Prod>]) -> Shape {
        Shape { attrs: Vec::new(), wild: Vec::new(), content: states.to_vec() }
    }
}

/// The states of a shape, numbered breadth-first from state 0 (the
/// schema's rules for attribute states).
pub(super) fn expand(s: &Shape) -> Result<Vec<Vec<Prod>>> {
    #[derive(Clone, Copy, PartialEq, Eq)]
    pub(super) enum Node {
        A(usize),
        C(usize),
    }
    let k = s.attrs.len();
    let nattr = k + usize::from(!s.wild.is_empty());
    if s.content.is_empty() {
        return Err(schema_err("a type with no content state"));
    }
    for p in s.content.iter().flatten() {
        if p.next().is_some_and(|n| n as usize >= s.content.len()) {
            return Err(schema_err(
                "a production to a state that does not exist",
            ));
        }
    }
    let prods = |n: Node| -> Vec<(Prod, Option<Node>)> {
        let content = |j: usize| {
            s.content[j]
                .iter()
                .map(|p| (p.clone(), p.next().map(|t| Node::C(t as usize))))
        };
        match n {
            Node::C(j) => content(j).collect(),
            Node::A(i) => {
                let mut v = Vec::new();
                let mut j = i;
                while j < k {
                    let (name, ty, req) = &s.attrs[j];
                    let to = if j + 1 < nattr {
                        Node::A(j + 1)
                    } else {
                        Node::C(0)
                    };
                    v.push((
                        Prod::At { name: name.clone(), ty: *ty, next: 0 },
                        Some(to),
                    ));
                    if *req {
                        break;
                    }
                    j += 1;
                }
                for w in &s.wild {
                    let p = match w {
                        None => Prod::AtAny { next: 0 },
                        Some(u) => Prod::AtUri { uri: u.clone(), next: 0 },
                    };
                    v.push((p, Some(Node::A(i))));
                }
                if !s.attrs[i..].iter().any(|a| a.2) {
                    v.extend(content(0));
                }
                v
            }
        }
    };
    let first = if nattr > 0 { Node::A(0) } else { Node::C(0) };
    let mut order = alloc::vec![first];
    let mut i = 0;
    while i < order.len() {
        for (_, to) in prods(order[i]) {
            if let Some(to) = to {
                if !order.contains(&to) {
                    order.push(to);
                }
            }
        }
        i += 1;
    }
    let num =
        |n: Node| order.iter().position(|&x| x == n).expect("ordered") as u32;
    Ok(order
        .iter()
        .map(|&n| {
            prods(n)
                .into_iter()
                .map(|(p, to)| match to {
                    Some(to) => p.map_next(|_| num(to)),
                    None => p,
                })
                .collect()
        })
        .collect())
}

/// The shape of a type grammar: attribute uses and content when the
/// states follow the schema's rules, otherwise every state as content.
pub(super) fn shape(states: &[Vec<Prod>]) -> Shape {
    let mut attrs: Vec<(OwnedName, SimpleTypeId, bool)> = Vec::new();
    while attrs.len() < states.len() {
        match states[attrs.len()].first() {
            Some(Prod::At { name, ty, next })
                if *next as usize == attrs.len() + 1 =>
            {
                attrs.push((name.clone(), *ty, false))
            }
            _ => break,
        }
    }
    let wild: Vec<Option<Box<str>>> = states[0]
        .iter()
        .filter_map(|p| match p {
            Prod::AtAny { .. } => Some(None),
            Prod::AtUri { uri, .. } => Some(Some(uri.clone())),
            _ => None,
        })
        .collect();
    let k = attrs.len();
    let nattr = k + usize::from(!wild.is_empty());
    if k >= states.len() {
        return Shape::explicit(states);
    }
    // A state that does not offer the content start ends at a required
    // use.
    for (i, st) in states[..k].iter().enumerate() {
        let ats = st.iter().filter(|p| matches!(p, Prod::At { .. })).count();
        let last = i + ats - 1;
        if last >= k {
            return Shape::explicit(states);
        }
        if last + 1 < k || st.iter().all(is_at) {
            attrs[last].2 = true;
        }
    }
    // The content start.
    let (start, c0) = if wild.is_empty() {
        (Some(k), states[k].clone())
    } else {
        let c0: Vec<Prod> =
            states[k].iter().filter(|p| !is_wild(p)).cloned().collect();
        ((nattr..states.len()).find(|&i| states[i] == c0), c0)
    };
    // Content states, breadth-first from the start.
    let mut ids: Vec<Option<u32>> = alloc::vec![None; states.len()];
    if let Some(s) = start {
        ids[s] = Some(0);
    }
    let mut order: Vec<Vec<Prod>> = alloc::vec![c0];
    let mut i = 0;
    while i < order.len() {
        let targets: Vec<u32> =
            order[i].iter().filter_map(Prod::next).collect();
        for t in targets {
            let t = t as usize;
            if t < nattr || t >= states.len() {
                return Shape::explicit(states);
            }
            if ids[t].is_none() {
                ids[t] = Some(order.len() as u32);
                order.push(states[t].clone());
            }
        }
        i += 1;
    }
    if (nattr..states.len()).any(|i| ids[i].is_none()) {
        return Shape::explicit(states);
    }
    let content = order
        .iter()
        .map(|st| {
            st.iter()
                .map(|p| p.map_next(|t| ids[t as usize].expect("numbered")))
                .collect()
        })
        .collect();
    let s = Shape { attrs, wild, content };
    match expand(&s) {
        Ok(back) if back == states => s,
        _ => Shape::explicit(states),
    }
}
