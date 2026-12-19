// src/dom/learn/stats.rs
//
// What the examples showed
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Counts and values kept from the examples, never whole documents.

use super::*;

#[derive(Debug, Default)]
pub(super) struct ElemStats {
    pub(super) uri: String,
    pub(super) local: String,
    pub(super) count: u64,
    pub(super) attrs: Vec<AttrStats>,
    /// Values of instances with no child elements.
    pub(super) text: Values,
    /// Instances with child elements.
    pub(super) with_children: u64,
    /// Some instance had text that is not whitespace and child
    /// elements, or instances with text and instances with children.
    pub(super) text_seen: bool,
    pub(super) mixed: bool,
    pub(super) nillable: bool,
    pub(super) nilled: u64,
    pub(super) model: Model,
}

#[derive(Debug, Default)]
pub(super) struct AttrStats {
    pub(super) uri: String,
    pub(super) local: String,
    pub(super) count: u64,
    pub(super) values: Values,
}

/// What the child sequences of all instances allow.
#[derive(Debug)]
pub(super) struct Model {
    /// Child element indexes in order of first appearance.
    pub(super) names: Vec<usize>,
    /// a just before b, of the names' first runs, in some instance.
    /// Each instance is a chain, so these pairs order all of it.
    pub(super) before: BTreeSet<(usize, usize)>,
    /// Instances in which each name appears.
    pub(super) present: BTreeMap<usize, u64>,
    pub(super) repeats: BTreeSet<usize>,
    /// Still a sequence: no name in two runs of one instance, and no
    /// order conflicts.
    pub(super) sequence: bool,
}

impl Default for Model {
    fn default() -> Self {
        Model {
            names: Vec::new(),
            before: BTreeSet::new(),
            present: BTreeMap::new(),
            repeats: BTreeSet::new(),
            sequence: true,
        }
    }
}

#[derive(Debug)]
pub(super) struct Frame {
    pub(super) elem: usize,
    /// Runs of children: element index and count.
    pub(super) runs: Vec<(usize, u64)>,
    pub(super) text: String,
    pub(super) text_nonws: bool,
    pub(super) nilled: bool,
    pub(super) attrs: Vec<usize>,
}

/// Which lexical types every value seen fits.
pub(super) const BOOL: u8 = 1;

pub(super) const INT: u8 = 2;

pub(super) const DECIMAL: u8 = 4;

pub(super) const DOUBLE: u8 = 8;

pub(super) const DATETIME: u8 = 16;

pub(super) const DATE: u8 = 32;

pub(super) const TIME: u8 = 64;

#[derive(Debug)]
pub(super) struct Values {
    pub(super) count: u64,
    pub(super) fits: u8,
    /// Integer range; `None` once a value is beyond i64.
    pub(super) range: Option<(i64, i64)>,
    pub(super) negative: bool,
    /// Candidate enumeration values, while there are few.
    pub(super) distinct: BTreeSet<String>,
    pub(super) many: bool,
}

impl Default for Values {
    fn default() -> Self {
        Values {
            count: 0,
            fits: 0x7F,
            range: None,
            negative: false,
            distinct: BTreeSet::new(),
            many: false,
        }
    }
}

impl Values {
    pub(super) fn add(&mut self, v: &str, max_enum: usize) {
        let first = self.count == 0;
        self.count += 1;
        // Test only the types no earlier value ruled out.
        let open = self.fits;
        let mut fits = 0;
        if open & BOOL != 0 && matches!(trim(v), "true" | "false") {
            fits |= BOOL;
        }
        let int = if open & INT != 0 { lexical::parse_int(v) } else { None };
        match int {
            Some(Ok(i)) => {
                fits |= INT;
                self.negative |= i < 0;
                if first {
                    self.range = Some((i, i));
                } else if let Some((lo, hi)) = &mut self.range {
                    *lo = (*lo).min(i);
                    *hi = (*hi).max(i);
                }
            }
            Some(Err((neg, _))) => {
                fits |= INT;
                self.negative |= neg;
                self.range = None;
                self.not_enum();
            }
            None => {}
        }
        if open & DECIMAL != 0 && lexical::parse_decimal(v).is_some() {
            fits |= DECIMAL;
        }
        if open & DOUBLE != 0 && lexical::parse_float(v).is_some() {
            fits |= DOUBLE;
        }
        for (bit, kind) in [
            (DATETIME, DateTimeKind::DateTime),
            (DATE, DateTimeKind::Date),
            (TIME, DateTimeKind::Time),
        ] {
            if open & bit != 0 && lexical::parse_datetime(v, kind).is_some() {
                fits |= bit;
            }
        }
        self.fits &= fits;
        if self.fits & INT == 0 {
            self.range = None;
        }
        if !self.many {
            if v.is_empty() || trim(v) != v {
                self.not_enum();
            } else if !self.distinct.contains(v) {
                if self.distinct.len() >= max_enum {
                    self.not_enum();
                } else {
                    self.distinct.insert(v.to_string());
                }
            }
        }
    }

    /// Gives up on an enumeration: too many values, or one that cannot
    /// be a member.
    fn not_enum(&mut self) {
        self.many = true;
        self.distinct.clear();
    }
}

/// `s` without XML whitespace at its ends.
fn trim(s: &str) -> &str {
    s.trim_matches([' ', '\t', '\n', '\r'])
}
