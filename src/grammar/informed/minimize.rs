// src/grammar/informed/minimize.rs
//
// Merging equivalent states
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! One form for each type grammar, however it was built.

use super::*;

/// The type grammar with equivalent states merged: states with the same
/// productions leading to equivalent states are one state (Moore's
/// partition refinement). State 0 stays state 0, and the others keep
/// the order of their first member. No event code changes: equivalent
/// states have the same productions in the same order.
///
/// So a grammar has one form however it was built: the XSD
/// compiler gives a repeated choice of N elements N states with the
/// same productions, and they become one.
///
/// ```
/// use exi::grammar::{GrammarSet, informed::{Prod, Representation}};
/// use exi::OwnedName;
/// let mut b = GrammarSet::builder();
/// let s = b.simple_type(None, Representation::String { charset: None });
/// let leaf = b.simple_content_type(None, s);
/// let x = b.element(OwnedName::new("", "x"), leaf, false);
/// let y = b.element(OwnedName::new("", "y"), leaf, false);
/// // (x | y)*: after x and after y the same productions, as a compiler may build it.
/// let any = |n| vec![Prod::Se { element: x, next: 1 }, Prod::Se { element: y, next: 2 }, Prod::EE];
/// let t = b.complex_type(None, vec![any(0), any(1), any(2)]);
/// let e = b.element(OwnedName::new("", "list"), t, false);
/// b.global(e);
/// assert_eq!(b.build()?.stats().states, 2 + 1);  // the simple content type's two states, and one
/// # Ok::<(), exi::Error>(())
/// ```
pub(super) fn minimize(states: &[Vec<Prod>]) -> Vec<Vec<Prod>> {
    use hashbrown::HashMap;
    let n = states.len();
    // States with the same productions, `next` aside, start in one
    // block.
    let mut block: Vec<u32> = alloc::vec![0; n];
    {
        let mut ids: HashMap<Vec<Prod>, u32, rustc_hash::FxBuildHasher> =
            HashMap::with_hasher(rustc_hash::FxBuildHasher);
        for (i, st) in states.iter().enumerate() {
            let k = ids.len() as u32;
            let shape = st.iter().map(|p| p.map_next(|_| 0)).collect();
            block[i] = *ids.entry(shape).or_insert(k);
        }
    }
    let count = refine(states, &mut block);
    if count == n {
        return states.to_vec();
    }
    // Blocks numbered in the order of their first state; state 0's
    // block is 0.
    let mut order: Vec<u32> = alloc::vec![u32::MAX; count];
    let mut k = 0;
    for &b in &block {
        if order[b as usize] == u32::MAX {
            order[b as usize] = k;
            k += 1;
        }
    }
    let mut out: Vec<Option<Vec<Prod>>> = alloc::vec![None; count];
    for (i, st) in states.iter().enumerate() {
        let b = order[block[i] as usize] as usize;
        if out[b].is_none() {
            out[b] = Some(
                st.iter()
                    .map(|p| p.map_next(|n| order[block[n as usize] as usize]))
                    .collect(),
            );
        }
    }
    out.into_iter().map(|s| s.expect("every block has a state")).collect()
}

/// Splits the blocks of `block` until the states of each block go,
/// production by production, to the same blocks; returns the number of
/// blocks. Hopcroft's method: each block that splits is checked again
/// through its smaller half only, so the work grows as m log n, where
/// Moore's (split everything, repeat until nothing splits) takes a
/// round for each state of a chain.
///
/// A production's label is its index in its state. The states of a
/// block share their productions' shapes, so either all of them have a
/// `next` at an index or none does.
fn refine(states: &[Vec<Prod>], block: &mut [u32]) -> usize {
    let n = states.len();
    // Edges into each state: (label, source).
    let mut into: Vec<Vec<(u32, u32)>> = alloc::vec![Vec::new(); n];
    for (i, st) in states.iter().enumerate() {
        for (l, p) in st.iter().enumerate() {
            if let Some(t) = p.next() {
                into[t as usize].push((l as u32, i as u32));
            }
        }
    }
    // The blocks as ranges of `elems`; `marked` states sit at the
    // front of their block's range.
    let count = block.iter().map(|&b| b as usize + 1).max().unwrap_or(0);
    let mut elems: Vec<u32> = (0..n as u32).collect();
    elems.sort_by_key(|&s| block[s as usize]);
    let mut loc = alloc::vec![0u32; n];
    let mut start = alloc::vec![0u32; count];
    let mut end = alloc::vec![0u32; count];
    for (i, &s) in elems.iter().enumerate() {
        loc[s as usize] = i as u32;
        let b = block[s as usize] as usize;
        if end[b] == 0 {
            start[b] = i as u32;
        }
        end[b] = i as u32 + 1;
    }
    let mut marked = alloc::vec![0u32; count];
    let mut waiting: Vec<u32> = (0..count as u32).collect();
    let mut in_waiting = alloc::vec![true; count];
    let mut edges: Vec<(u32, u32)> = Vec::new();
    let mut touched: Vec<u32> = Vec::new();
    while let Some(c) = waiting.pop() {
        in_waiting[c as usize] = false;
        edges.clear();
        for &t in &elems[start[c as usize] as usize..end[c as usize] as usize]
        {
            edges.extend_from_slice(&into[t as usize]);
        }
        edges.sort_unstable();
        for same in edges.chunk_by(|x, y| x.0 == y.0) {
            for &(_, s) in same {
                let b = block[s as usize] as usize;
                let i = loc[s as usize];
                let j = start[b] + marked[b];
                if i < j {
                    continue;
                }
                let other = elems[j as usize];
                elems.swap(i as usize, j as usize);
                loc[other as usize] = i;
                loc[s as usize] = j;
                if marked[b] == 0 {
                    touched.push(b as u32);
                }
                marked[b] += 1;
            }
            for b in touched.drain(..) {
                let b = b as usize;
                let m = core::mem::take(&mut marked[b]);
                if m == end[b] - start[b] {
                    continue;
                }
                // The marked states become a new block.
                let nb = start.len() as u32;
                start.push(start[b]);
                end.push(start[b] + m);
                marked.push(0);
                start[b] += m;
                let (lo, hi) = (start[nb as usize], end[nb as usize]);
                for &s in &elems[lo as usize..hi as usize] {
                    block[s as usize] = nb;
                }
                let small = if in_waiting[b] || m <= end[b] - start[b] {
                    nb
                } else {
                    b as u32
                };
                in_waiting.push(false);
                waiting.push(small);
                in_waiting[small as usize] = true;
            }
        }
    }
    start.len()
}
