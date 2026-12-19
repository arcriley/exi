// src/grammar/exig/walk.rs
//
// Canonical order
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! The order of types, states and elements in an `.exig` file.

use super::*;

/// Things renumbered in the order they are added.
pub(super) struct Numbered {
    /// The new number of each old one, once added.
    pub(super) new: Vec<Option<u32>>,
    /// The old numbers, in the new order.
    pub(super) order: Vec<usize>,
}

impl Numbered {
    pub(super) fn new(n: usize) -> Self {
        Numbered { new: alloc::vec![None; n], order: Vec::new() }
    }

    /// Gives `old` the next number; `false` when it has one.
    pub(super) fn add(&mut self, old: usize) -> bool {
        if self.new[old].is_some() {
            return false;
        }
        self.new[old] = Some(self.order.len() as u32);
        self.order.push(old);
        true
    }

    /// The new number of `old`, which has been added.
    pub(super) fn get(&self, old: u32) -> u32 {
        self.new[old as usize].expect("added")
    }
}

/// States in breadth-first order from state 0, following productions in
/// order.
pub(super) fn state_order(states: &[Vec<IProd>]) -> Numbered {
    let mut out = Numbered::new(states.len());
    out.add(0);
    let mut i = 0;
    while i < out.order.len() {
        for p in &states[out.order[i]] {
            if p.term != Terminal::EE {
                out.add(p.next as usize);
            }
        }
        i += 1;
    }
    out
}

/// The canonical walk: first-reach numbers of types, elements and
/// simple types.
pub(super) struct Walk {
    pub(super) types: Numbered,
    pub(super) elements: Numbered,
    pub(super) simple: Numbered,
    pub(super) walked: Vec<bool>,
}

impl Walk {
    pub(super) fn element(&mut self, s: &Schema, e: usize) {
        if self.elements.add(e) {
            self.ty(s, s.elements[e].ty.0 as usize);
        }
    }

    pub(super) fn ty(&mut self, s: &Schema, t: usize) {
        if core::mem::replace(&mut self.walked[t], true) {
            return;
        }
        self.types.add(t);
        let td = &s.types[t];
        for st in state_order(&td.states).order {
            for p in &td.states[st] {
                if let Some(ty) = p.ty {
                    self.simple(s, ty);
                }
                if let Some(e) = p.elem {
                    self.element(s, e.0 as usize);
                }
            }
        }
    }

    pub(super) fn simple(&mut self, s: &Schema, t: SimpleTypeId) {
        if !self.simple.add(t.0 as usize) {
            return;
        }
        match s.rep(t) {
            Representation::List(dep)
            | Representation::Enumeration { base: dep, .. } => {
                self.simple(s, *dep)
            }
            _ => {}
        }
    }

    pub(super) fn simple_id(&self, t: SimpleTypeId) -> SimpleTypeId {
        SimpleTypeId(self.simple.get(t.0))
    }
}
