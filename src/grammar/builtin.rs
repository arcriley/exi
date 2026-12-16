// src/grammar/builtin.rs
//
// Built-in grammars that learn in schema-less streams
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! # Document grammar (option `fragment` off)
//!
//! | State | Production | Code |
//! |---|---|---|
//! | Document | SD → DocContent | 0 |
//! | DocContent | SE(\*) → DocEnd | 0 |
//! | | DT → DocContent | 1.0 |
//! | | CM → DocContent | 1.1.0 |
//! | | PI → DocContent | 1.1.1 |
//! | DocEnd | ED | 0 |
//! | | CM → DocEnd | 1.0 |
//! | | PI → DocEnd | 1.1 |
//!
//! # Fragment grammar (option `fragment` on)
//!
//! | State | Production | Code |
//! |---|---|---|
//! | Fragment | SD → FragmentContent | 0 |
//! | FragmentContent | SE(\*) → FragmentContent | 0 |
//! | | ED | 1 |
//! | | CM → FragmentContent | 2.0 |
//! | | PI → FragmentContent | 2.1 |
//!
//! FragmentContent learns: when SE(\*) matches a name `q`, a production
//! SE(q) → FragmentContent is added with code 0, and the first part of
//! every other code grows by one. DocContent does not need to learn: it
//! is left after one element.
//!
//! # Element grammars
//!
//! Each element name has one built-in element grammar for the whole
//! stream, created when the name is first met as SE(\*), and shared by
//! every element with that name, wherever it occurs. It has two states.
//! Before pruning:
//!
//! | State | Production | Code |
//! |---|---|---|
//! | StartTagContent | EE | 0.0 |
//! | | AT(\*) → StartTagContent | 0.1 |
//! | | NS → StartTagContent | 0.2 |
//! | | SC → Fragment | 0.3 |
//! | | SE(\*) → ElementContent | 0.4 |
//! | | CH → ElementContent | 0.5 |
//! | | ER → ElementContent | 0.6 |
//! | | CM → ElementContent | 0.7.0 |
//! | | PI → ElementContent | 0.7.1 |
//! | ElementContent | EE | 0 |
//! | | SE(\*) → ElementContent | 1.0 |
//! | | CH → ElementContent | 1.1 |
//! | | ER → ElementContent | 1.2 |
//! | | CM → ElementContent | 1.3.0 |
//! | | PI → ElementContent | 1.3.1 |
//!
//! With default options (nothing preserved, not self-contained) this
//! prunes to: StartTagContent `EE 0.0, AT(*) 0.1, SE(*) 0.2, CH 0.3`
//! and ElementContent `EE 0, SE(*) 1.0, CH 1.1`. A fresh
//! StartTagContent therefore has one first-level value (0 bits) and
//! four second-level values (2 bits).
//!
//! An SE production enters the child's element grammar at
//! StartTagContent; when the child's EE is read, the parent continues
//! in the state the SE production names.
//!
//! # Learning
//!
//! Learned productions are added with code 0 at the first level, and
//! the first part of every other code in that state grows by one. They
//! are learned only in the state where their event happened:
//!
//! | Event matched | In state | Learned production | Condition |
//! |---|---|---|---|
//! | SE(\*) with name `q` | StartTagContent | SE(q) → ElementContent | always |
//! | SE(\*) with name `q` | ElementContent | SE(q) → ElementContent | always |
//! | AT(\*) with name `q` | StartTagContent | AT(q) → StartTagContent | unless `q` is `xsi:type` and an AT(xsi:type) production with a one-part code exists |
//! | CH | StartTagContent | CH → ElementContent | unless a CH production with a one-part code exists |
//! | CH | ElementContent | CH → ElementContent | unless a CH production with a one-part code exists |
//! | EE | StartTagContent | EE | unless an EE production with a one-part code exists |
//!
//! NS, SC, ER, CM and PI never cause learning. "Always" means a reader
//! learns even when an equal production already exists, because the
//! stream used SE(\*); a libexi writer always uses the learned
//! production, so it never causes a duplicate.
//!
//! Learning counts toward `Limits::max_learned_productions`, and
//! creating an element grammar counts as one too.
//!
//! # Values in built-in grammars
//!
//! Attribute values and character content are strings (with the string
//! tables), except the value of `xsi:type`, which is a name (URI, local
//! name, prefix) unless `Preserve.lexicalValues` is on. (`xsi:nil` is a
//! string in schema-less streams; to be confirmed against a fixture
//! before this module is marked done.)
//!
//! # Self-contained elements
//!
//! The SC production follows an SE. Then: the encoder pads to an octet;
//! the string tables and every learned grammar are saved and reset to
//! the stream's initial state; the element is coded as a fragment body
//! `SD, SE(q), its content, EE, ED` with the fragment grammar,
//! where `q` is the element's name; the encoder pads to an octet again;
//! and the saved state is restored. The parent continues as if the
//! element had been an ordinary child.

use alloc::vec::Vec;

use crate::grammar::{EventCode, Terminal};
use crate::{Error, ErrorKind, Options, Preserve, Result};

fn limit() -> Error {
    Error::new(ErrorKind::Limit, "max_learned_productions reached")
}

fn internal(detail: &'static str) -> Error {
    Error::new(ErrorKind::Internal, detail)
}

/// Which pruned productions an options set keeps (module documentation
/// of [`crate::grammar`]).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Keep {
    pub ns: bool,
    pub sc: bool,
    pub dtd: bool,
    pub comments: bool,
    pub pis: bool,
}

impl Keep {
    pub fn from_options(o: &Options) -> Self {
        let p = o.preserve();
        Keep {
            ns: p.contains(Preserve::PREFIXES),
            sc: o.self_contained(),
            dtd: p.contains(Preserve::DTD),
            comments: p.contains(Preserve::COMMENTS),
            pis: p.contains(Preserve::PIS),
        }
    }
}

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

/// One element name's built-in grammar.
///
/// Everything kept: nine StartTagContent productions, a third level for
/// CM and PI.
///
/// Learning inserts at 0 and shifts the rest.
///
/// The learning budget: at 0, learning fails and nothing changes.
#[derive(Clone, Debug)]
pub struct ElementGrammar {
    start_tag: CodeTable,
    content: CodeTable,
}

/// What an event teaches an element grammar (module table "Learning").
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Learn {
    SE(crate::NameId),
    AT(crate::NameId),
    /// `xsi:type` met through AT(\*).
    XsiType(crate::NameId),
    CH,
    EE,
}

impl ElementGrammar {
    pub fn new(keep: Keep) -> Self {
        use Terminal::*;
        let c = EventCode::new;
        let start = [
            (EE, c(&[0, 0])),
            (AtAny, c(&[0, 1])),
            (NS, c(&[0, 2])),
            (SC, c(&[0, 3])),
            (SeAny, c(&[0, 4])),
            (CH, c(&[0, 5])),
            (ER, c(&[0, 6])),
            (CM, c(&[0, 7, 0])),
            (PI, c(&[0, 7, 1])),
        ];
        let content = [
            (EE, c(&[0])),
            (SeAny, c(&[1, 0])),
            (CH, c(&[1, 1])),
            (ER, c(&[1, 2])),
            (CM, c(&[1, 3, 0])),
            (PI, c(&[1, 3, 1])),
        ];
        ElementGrammar {
            start_tag: CodeTable::pruned(&start, keeps(keep)),
            content: CodeTable::pruned(&content, keeps(keep)),
        }
    }
    pub fn start_tag(&self) -> &CodeTable {
        &self.start_tag
    }
    pub fn content(&self) -> &CodeTable {
        &self.content
    }
    /// Learns in StartTagContent, as the module table says. A
    /// production the table says not to learn changes nothing and costs
    /// nothing. `budget` is what remains of
    /// `Limits::max_learned_productions`; each production learned takes
    /// one.
    ///
    /// # Errors
    ///
    /// `ErrorKind::Limit` when `budget` is 0; nothing changes.
    /// `ErrorKind::Internal` for `Learn::EE` in ElementContent (EE is
    /// always there).
    pub fn learn_start_tag(
        &mut self,
        l: Learn,
        budget: &mut u64,
    ) -> Result<()> {
        let t = match l {
            Learn::SE(q) => Terminal::SE(q),
            Learn::XsiType(q)
                if self.start_tag.has_one_part(Terminal::AT(q)) =>
            {
                return Ok(());
            }
            Learn::AT(q) | Learn::XsiType(q) => Terminal::AT(q),
            Learn::CH if self.start_tag.has_one_part(Terminal::CH) => {
                return Ok(());
            }
            Learn::CH => Terminal::CH,
            Learn::EE if self.start_tag.has_one_part(Terminal::EE) => {
                return Ok(());
            }
            Learn::EE => Terminal::EE,
        };
        spend(budget)?;
        self.start_tag.insert_front(t);
        Ok(())
    }
    /// Learns in ElementContent: `SE` and `CH` only.
    pub fn learn_content(&mut self, l: Learn, budget: &mut u64) -> Result<()> {
        let t = match l {
            Learn::SE(q) => Terminal::SE(q),
            Learn::CH if self.content.has_one_part(Terminal::CH) => {
                return Ok(());
            }
            Learn::CH => Terminal::CH,
            Learn::EE | Learn::AT(_) | Learn::XsiType(_) => {
                return Err(internal("ElementContent learns only SE and CH"));
            }
        };
        spend(budget)?;
        self.content.insert_front(t);
        Ok(())
    }
}

/// The document and fragment grammars' top-level states after pruning.
#[derive(Clone, Debug)]
pub struct TopLevel {
    content: CodeTable,
    end: Option<CodeTable>,
}

impl TopLevel {
    pub fn document(keep: Keep) -> Self {
        use Terminal::*;
        let c = EventCode::new;
        let content = [
            (SeAny, c(&[0])),
            (DT, c(&[1, 0])),
            (CM, c(&[1, 1, 0])),
            (PI, c(&[1, 1, 1])),
        ];
        let end = [(ED, c(&[0])), (CM, c(&[1, 0])), (PI, c(&[1, 1]))];
        TopLevel {
            content: CodeTable::pruned(&content, keeps(keep)),
            end: Some(CodeTable::pruned(&end, keeps(keep))),
        }
    }
    pub fn fragment(keep: Keep) -> Self {
        use Terminal::*;
        let c = EventCode::new;
        let content = [
            (SeAny, c(&[0])),
            (ED, c(&[1])),
            (CM, c(&[2, 0])),
            (PI, c(&[2, 1])),
        ];
        TopLevel {
            content: CodeTable::pruned(&content, keeps(keep)),
            end: None,
        }
    }
    /// DocContent, or FragmentContent.
    pub fn content(&self) -> &CodeTable {
        &self.content
    }
    /// DocEnd. A fragment has no separate end state: this returns its
    /// FragmentContent.
    pub fn end(&self) -> &CodeTable {
        self.end.as_ref().unwrap_or(&self.content)
    }
    /// FragmentContent learning (module documentation).
    ///
    /// # Errors
    ///
    /// `ErrorKind::Limit` when `budget` is 0; `ErrorKind::Internal` for
    /// a document.
    pub fn learn_fragment_se(
        &mut self,
        name: crate::NameId,
        budget: &mut u64,
    ) -> Result<()> {
        if self.end.is_some() {
            return Err(internal("a document's top level does not learn"));
        }
        spend(budget)?;
        self.content.insert_front(Terminal::SE(name));
        Ok(())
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

    fn has_one_part(&self, t: Terminal) -> bool {
        self.entries.iter().any(|(x, c)| *x == t && c.len() == 1)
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
        return Err(limit());
    }
    *budget -= 1;
    Ok(())
}

pub(crate) fn keeps(keep: Keep) -> impl Fn(Terminal) -> bool {
    move |t| match t {
        Terminal::NS => keep.ns,
        Terminal::SC => keep.sc,
        Terminal::DT | Terminal::ER => keep.dtd,
        Terminal::CM => keep.comments,
        Terminal::PI => keep.pis,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn fidelity_controls_event_codes() {
        use crate::grammar::{
            EventCode, Terminal,
            builtin::{ElementGrammar, Keep},
        };
        let all =
            Keep { ns: true, sc: true, dtd: true, comments: true, pis: true };
        let st = ElementGrammar::new(all).start_tag().clone();
        assert_eq!(st.code(Terminal::SC), Some(EventCode::new(&[0, 3])));
        assert_eq!(st.code(Terminal::PI), Some(EventCode::new(&[0, 7, 1])));
        assert_eq!(st.lookup(&[0, 7]), None);
        for &(term, code) in st.entries() {
            assert_eq!(st.lookup(code.parts()), Some((term, code)));
        }
        assert_eq!((st.count(&[0]), st.count(&[0, 7])), (8, 2));
        let only_pis = Keep { pis: true, ..Keep::default() };
        let st = ElementGrammar::new(only_pis).start_tag().clone();
        assert_eq!(st.code(Terminal::PI), Some(EventCode::new(&[0, 4, 0]))); // renumbered
        assert_eq!((st.count(&[0]), st.count(&[0, 4])), (5, 1));
    }

    #[test]
    fn learning_obeys_budget() -> crate::Result<()> {
        use super::{ElementGrammar, Keep, Learn};
        use crate::{ErrorKind, NameId};
        let mut g = ElementGrammar::new(Keep::default());
        let mut budget = 1;
        g.learn_start_tag(Learn::CH, &mut budget)?;
        for &(term, code) in g.start_tag().entries() {
            assert_eq!(g.start_tag().lookup(code.parts()), Some((term, code)));
        }
        assert_eq!(budget, 0);
        let err = g
            .learn_start_tag(
                Learn::AT(NameId { uri: 0, local: 0 }),
                &mut budget,
            )
            .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Limit);
        assert_eq!(g.start_tag().count(&[]), 2); // CH and the 0.x group
        Ok(())
    }
}
