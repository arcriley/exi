// src/dom/held.rs
//
// Strings a document holds
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! The names a [`Document`] holds in the global string tables: one
//! reference for each string, however many nodes use it.

use super::*;

/// Distinct global string ids held once per document (released on
/// drop). Uses a small bitset for dense ids `< 16384` (3-instruction
/// hot-path check) and a hash set for higher ids.
pub(super) struct IdSet {
    pub(super) bits: Vec<u64>,
    pub(super) big: HashSet<u32, FxBuildHasher>,
    pub(super) held: Vec<u32>,
}

const BITSET_LIMIT: usize = 16384;

impl IdSet {
    pub(super) fn new() -> Self {
        IdSet {
            bits: Vec::new(),
            big: HashSet::with_hasher(FxBuildHasher),
            held: Vec::new(),
        }
    }

    /// Marks `id` as held by this document; returns `true` if it was
    /// absent.
    #[inline]
    pub(super) fn insert(&mut self, id: u32) -> bool {
        let idx = id as usize;
        if idx < BITSET_LIMIT {
            let word = idx >> 6;
            let bit = 1u64 << (idx & 63);
            if word < self.bits.len() && (self.bits[word] & bit) != 0 {
                return false;
            }
            return self.insert_bit_slow(id, word, bit);
        }
        self.insert_big(id)
    }

    #[cold]
    fn insert_bit_slow(&mut self, id: u32, word: usize, bit: u64) -> bool {
        if word >= self.bits.len() {
            self.bits.resize(word + 1, 0);
        }
        self.bits[word] |= bit;
        self.held.push(id);
        true
    }

    #[cold]
    fn insert_big(&mut self, id: u32) -> bool {
        if self.big.insert(id) {
            self.held.push(id);
            true
        } else {
            false
        }
    }
}

/// A global string table a document holds names of, with the document's
/// record of the ids it holds.
pub(super) trait HeldKind: Kind {
    fn table(s: &GlobalStrings) -> &GlobalTable<Self>;
    fn held<'d>(d: &'d mut DocInner<'_>) -> &'d mut IdSet;
}

impl HeldKind for Uri {
    fn table(s: &GlobalStrings) -> &GlobalTable<Self> {
        s.uris()
    }
    fn held<'d>(d: &'d mut DocInner<'_>) -> &'d mut IdSet {
        &mut d.held_uris
    }
}

impl HeldKind for Local {
    fn table(s: &GlobalStrings) -> &GlobalTable<Self> {
        s.locals()
    }
    fn held<'d>(d: &'d mut DocInner<'_>) -> &'d mut IdSet {
        &mut d.held_locals
    }
}

impl HeldKind for Prefix {
    fn table(s: &GlobalStrings) -> &GlobalTable<Self> {
        s.prefixes()
    }
    fn held<'d>(d: &'d mut DocInner<'_>) -> &'d mut IdSet {
        &mut d.held_prefixes
    }
}

/// The string of a name id; `""` for `NO_ID`.
pub(super) fn name_str<K: HeldKind>(strings: &GlobalStrings, id: u32) -> &str {
    if id == NO_ID {
        ""
    } else {
        K::table(strings).resolve(StrId::from_raw(id))
    }
}

/// Gives back the references the document holds in one table.
pub(super) fn release_held<K: HeldKind>(d: &mut DocInner<'_>) {
    let table = K::table(d.strings);
    for id in K::held(d).held.drain(..) {
        table.release(StrId::from_raw(id));
    }
}

impl<'g> Document<'g> {
    /// Holds a live id: the document takes a reference the first time.
    #[inline]
    pub(super) fn hold<K: HeldKind>(&mut self, id: StrId<K>) {
        let d = self.dm();
        let table = K::table(d.strings);
        if K::held(d).insert(id.index()) {
            table.retain(id);
        }
    }

    /// As [`hold`](Self::hold), taking over the reference of `h`.
    pub(super) fn keep<K: HeldKind>(&mut self, h: Held<'_, K>) -> StrId<K> {
        let id = h.id();
        if K::held(self.dm()).insert(id.index()) {
            core::mem::forget(h);
        }
        id
    }

    /// The id of `s`, held by the document.
    pub(super) fn intern<K: HeldKind>(&mut self, s: &str) -> Result<StrId<K>> {
        let table = K::table(self.d().strings);
        if let Some(id) = table.get(s) {
            self.hold(id);
            return Ok(id);
        }
        // A new entry comes with a reference, which the document keeps.
        let id = table.intern_id(s)?;
        if !K::held(self.dm()).insert(id.index()) {
            table.release(id);
        }
        Ok(id)
    }
}
