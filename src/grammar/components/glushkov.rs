// src/grammar/components/glushkov.rs
//
// Glushkov's construction
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Positions in a content model, and which can follow which.

use super::*;

/// What a position matches. Elements compare by name: two declarations
/// of one name in one content model are one terminal.
#[derive(Clone, Debug)]
pub(super) enum TermKey {
    Elem(ElementId, OwnedName),
    Uri(String),
    Any,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum OrderKey {
    Elem(Box<str>, Box<str>),
    Uri(String),
    Any,
}

impl TermKey {
    fn order_key(&self) -> OrderKey {
        match self {
            TermKey::Elem(_, n) => {
                OrderKey::Elem(n.uri.clone(), n.local.clone())
            }
            TermKey::Uri(u) => OrderKey::Uri(u.clone()),
            TermKey::Any => OrderKey::Any,
        }
    }
    pub(super) fn rank(&self) -> u8 {
        match self {
            TermKey::Elem(..) => 0,
            TermKey::Uri(_) => 1,
            TermKey::Any => 2,
        }
    }
}

/// Positions of a content model (Glushkov's construction): each element
/// or wildcard occurrence, after occurrences are unrolled, is one
/// position.
#[derive(Default)]
pub(super) struct Glushkov {
    pub(super) keys: Vec<Vec<TermKey>>,
    pub(super) follow: Vec<BTreeSet<usize>>,
    /// Terminals mapped to order of first appearance: schema order for
    /// SE productions.
    pub(super) seen: BTreeMap<OrderKey, usize>,
    /// Follow entries added and read so far, and the most allowed.
    pub(super) work: usize,
    pub(super) budget: usize,
    /// The most positions allowed.
    pub(super) max_states: usize,
}

pub(super) struct Frag {
    pub(super) nullable: bool,
    pub(super) first: BTreeSet<usize>,
    pub(super) last: BTreeSet<usize>,
}

/// `a ∪ b`, adding the smaller set to the larger.
pub(super) fn union(
    a: BTreeSet<usize>,
    b: BTreeSet<usize>,
) -> BTreeSet<usize> {
    let (mut big, small) = if a.len() < b.len() { (b, a) } else { (a, b) };
    big.extend(small);
    big
}

impl Glushkov {
    pub(super) fn order(&self, k: &TermKey) -> usize {
        self.seen.get(&k.order_key()).copied().unwrap_or(usize::MAX)
    }

    pub(super) fn empty() -> Frag {
        Frag { nullable: true, first: BTreeSet::new(), last: BTreeSet::new() }
    }

    /// `ErrorKind::Limit` once the work passes the budget.
    pub(super) fn spend(&mut self, n: usize) -> Result<()> {
        self.work = self.work.saturating_add(n);
        if self.work > self.budget {
            return Err(Error::new(
                ErrorKind::Limit,
                "a content model too large for max_states",
            ));
        }
        Ok(())
    }

    fn seq(&mut self, a: Frag, b: Frag) -> Result<Frag> {
        self.spend(a.last.len().saturating_mul(b.first.len()))?;
        for &l in &a.last {
            self.follow[l].extend(b.first.iter().copied());
        }
        let first = if a.nullable { union(a.first, b.first) } else { a.first };
        let last = if b.nullable { union(a.last, b.last) } else { b.last };
        Ok(Frag { nullable: a.nullable && b.nullable, first, last })
    }

    /// `ErrorKind::Limit` once the positions pass `max_states`.
    fn room(&self) -> Result<()> {
        if self.keys.len() > self.max_states {
            return Err(too_many_states());
        }
        Ok(())
    }

    pub(super) fn particle(&mut self, p: &Particle) -> Result<Frag> {
        self.room()?;
        let mut out = Self::empty();
        for _ in 0..p.min {
            let t = self.term(&p.term)?;
            out = self.seq(out, t)?;
            self.room()?;
        }
        match p.max {
            None => {
                let t = self.term(&p.term)?;
                self.spend(t.last.len().saturating_mul(t.first.len()))?;
                for &l in &t.last {
                    let f: Vec<usize> = t.first.iter().copied().collect();
                    self.follow[l].extend(f);
                }
                let star =
                    Frag { nullable: true, first: t.first, last: t.last };
                out = self.seq(out, star)?;
            }
            Some(max) => {
                // Up to max − min more copies, nested: (t (t (t)?)?)?.
                // The same language as t? t? t?, where each copy would
                // follow every later one, but each copy is followed
                // only by the next, so the work grows with the copies
                // and not their cube.
                let mut copies = Vec::new();
                for _ in p.min..max {
                    copies.push(self.term(&p.term)?);
                    self.room()?;
                }
                let mut rest = Self::empty();
                for t in copies.into_iter().rev() {
                    rest = Frag { nullable: true, ..self.seq(t, rest)? };
                }
                out = self.seq(out, rest)?;
            }
        }
        Ok(out)
    }

    pub(super) fn term(&mut self, t: &Term) -> Result<Frag> {
        match t {
            Term::Elem(es) => {
                let keys: Vec<TermKey> = es
                    .iter()
                    .map(|(e, n)| TermKey::Elem(*e, n.clone()))
                    .collect();
                Ok(self.position(keys))
            }
            Term::Any(Wild::Any) => {
                Ok(self.position(alloc::vec![TermKey::Any]))
            }
            Term::Any(Wild::List(us)) => Ok(self.position(
                us.iter().map(|u| TermKey::Uri(u.clone())).collect(),
            )),
            Term::Seq(items) => {
                let mut out = Self::empty();
                for it in items {
                    let f = self.particle(it)?;
                    out = self.seq(out, f)?;
                }
                Ok(out)
            }
            Term::Choice(items) | Term::All(items) => {
                let mut out =
                    Frag { nullable: items.is_empty(), ..Self::empty() };
                for it in items {
                    let f = self.particle(it)?;
                    out.nullable |= f.nullable;
                    out.first.extend(f.first);
                    out.last.extend(f.last);
                }
                Ok(out)
            }
        }
    }

    pub(super) fn position(&mut self, keys: Vec<TermKey>) -> Frag {
        let p = self.keys.len();
        for k in &keys {
            let next = self.seen.len();
            self.seen.entry(k.order_key()).or_insert(next);
        }
        self.keys.push(keys);
        self.follow.push(BTreeSet::new());
        Frag { nullable: false, first: [p].into(), last: [p].into() }
    }
}

/// Work allowed per state, in follow entries: positions added to
/// follow sets and positions read from them. A model with few states
/// can still have thousands of positions in each one.
pub(super) const WORK_PER_STATE: usize = 64;

pub(super) fn too_many_states() -> Error {
    Error::new(
        ErrorKind::Limit,
        "a content model with more states than max_states",
    )
}
