// src/grammar/builtin/table.rs
//
// Tables of event codes
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Event codes of one grammar (EXI §6.2), and how it grows.

use super::*;

/// The productions of one state with their codes, after pruning, in
/// code order.
///
/// `count(prefix)` gives how many values the next part takes after the
/// parts in `prefix`: what [`write_event_code`](crate::coding::datatypes::write_event_code) and
/// [`read_code_part`](crate::coding::datatypes::read_code_part) need.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeTable {
    entries: Vec<(Terminal, EventCode)>,
}

impl CodeTable {
    pub fn entries(&self) -> &[(Terminal, EventCode)] {
        &self.entries
    }
    /// The code of the first production matching `t`.
    pub fn code(&self, t: Terminal) -> Option<EventCode> {
        self.entries.iter().find(|(x, _)| *x == t).map(|(_, c)| *c)
    }
    /// The number of values the part after `prefix` takes (`prefix`
    /// empty: the first part).
    #[inline]
    pub fn count(&self, prefix: &[u32]) -> u32 {
        if prefix.is_empty() {
            return self.entries.last().map_or(0, |(_, c)| c.parts[0] + 1);
        }
        let depth = prefix.len();
        let end = self.entries.partition_point(|(_, c)| {
            let parts = c.parts();
            &parts[..depth.min(parts.len())] <= prefix
        });
        self.entries[..end]
            .last()
            .and_then(|(_, c)| c.parts().strip_prefix(prefix))
            .and_then(|suffix| suffix.first())
            .map_or(0, |part| part + 1)
    }
    /// The production and its code for exactly `parts`, if any. When
    /// `parts` is the prefix of longer codes, returns `None`: read
    /// another part.
    #[inline]
    pub fn lookup(&self, parts: &[u32]) -> Option<(Terminal, EventCode)> {
        if let [first] = parts {
            if let Some((term, code)) = self.entries.get(*first as usize) {
                if code.parts[0] == *first {
                    return (code.len() == 1).then_some((*term, *code));
                }
            }
        }
        self.entries
            .binary_search_by(|(_, c)| c.parts().cmp(parts))
            .ok()
            .map(|i| self.entries[i])
    }
}

impl CodeTable {
    /// Keeps the productions whose terminal `keep` accepts, from a full
    /// table in code order, and renumbers each level so its values stay
    /// contiguous.
    pub(crate) fn pruned(
        full: &[(Terminal, EventCode)],
        keep: impl Fn(Terminal) -> bool,
    ) -> CodeTable {
        let mut entries = Vec::with_capacity(full.len());
        let mut previous: Option<EventCode> = None;
        let mut ranks = [0; 3];
        for &(term, code) in full {
            if !keep(term) {
                continue;
            }
            if let Some(prev) = previous {
                // Entries are leaves in code order. After a shared
                // prefix, advance to the next sibling and restart its
                // child ranks.
                let level = prev
                    .parts()
                    .iter()
                    .zip(code.parts())
                    .take_while(|(a, b)| a == b)
                    .count();
                ranks[level] += 1;
                ranks[level + 1..].fill(0);
            }
            entries.push((term, EventCode::new(&ranks[..code.parts().len()])));
            previous = Some(code);
        }
        CodeTable { entries }
    }

    /// One-part codes 0, 1, 2, … in the order given.
    pub(crate) fn flat(
        terminals: impl IntoIterator<Item = Terminal>,
    ) -> CodeTable {
        CodeTable {
            entries: terminals
                .into_iter()
                .enumerate()
                .map(|(i, t)| (t, EventCode::new(&[i as u32])))
                .collect(),
        }
    }

    /// Appends `t` with the code `parts`.
    pub(crate) fn push(&mut self, t: Terminal, parts: &[u32]) {
        self.entries.push((t, EventCode::new(parts)));
    }

    /// Learns `t` for one unit of `budget`.
    pub(super) fn learn(
        &mut self,
        t: Terminal,
        budget: &mut u64,
    ) -> Result<()> {
        spend(budget)?;
        self.insert_front(t);
        Ok(())
    }

    /// As [`learn`](Self::learn), unless `t` already has a code of one
    /// part.
    pub(super) fn learn_once(
        &mut self,
        t: Terminal,
        budget: &mut u64,
    ) -> Result<()> {
        if self.entries.iter().any(|(x, c)| *x == t && c.len() == 1) {
            return Ok(());
        }
        self.learn(t, budget)
    }

    /// Adds `t` with code 0 and shifts the first part of every other
    /// code.
    fn insert_front(&mut self, t: Terminal) {
        for (_, c) in &mut self.entries {
            c.parts[0] += 1;
        }
        self.entries.insert(0, (t, EventCode::new(&[0])));
    }
}

/// Spends one unit of the learning budget, or fails without change.
fn spend(budget: &mut u64) -> Result<()> {
    if *budget == 0 {
        return Err(Error::new(
            ErrorKind::Limit,
            "max_learned_productions reached",
        ));
    }
    *budget -= 1;
    Ok(())
}
