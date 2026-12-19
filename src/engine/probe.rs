// src/engine/probe.rs
//
// String table views for decoding incomplete events
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use alloc::vec::Vec;

use super::err;
use crate::coding::names::{ReadTables, ValueRead};
use crate::strings::ValueId;
use crate::tables::SessionTables;
use crate::{ErrorKind, NameId, Result};

/// [`ReadTables`] over session tables that changes nothing: additions
/// are only counted, so numbers come out as the real additions would
/// give them. Lookups of entries added in the same event return `None`;
/// an event never refers to an entry it adds.
pub(crate) struct Probe<'p, 'a> {
    t: &'p SessionTables<'a>,
    uris: u32,
    locals: Vec<(u32, u32)>,
    prefixes: Vec<(u32, u32)>,
    /// Values added: in all, and by name for the local partitions.
    values: u32,
    local_values: Vec<(NameId, u32)>,
}

impl<'p, 'a> Probe<'p, 'a> {
    pub fn new(t: &'p SessionTables<'a>) -> Self {
        Probe {
            t,
            uris: 0,
            locals: Vec::new(),
            prefixes: Vec::new(),
            values: 0,
            local_values: Vec::new(),
        }
    }

    fn local_added(&self, name: NameId) -> u32 {
        self.local_values
            .iter()
            .find(|(n, _)| *n == name)
            .map_or(0, |(_, k)| *k)
    }
}

fn bump(v: &mut Vec<(u32, u32)>, uri: u32) {
    match v.iter_mut().find(|(u, _)| *u == uri) {
        Some((_, n)) => *n += 1,
        None => v.push((uri, 1)),
    }
}

fn added(v: &[(u32, u32)], uri: u32) -> u32 {
    v.iter().find(|(u, _)| *u == uri).map_or(0, |(_, n)| *n)
}

impl ReadTables for Probe<'_, '_> {
    fn uri_count(&self) -> u32 {
        self.t.uri_count() + self.uris
    }
    fn add_uri(&mut self, _: &str) -> Result<u32> {
        let n = self.uri_count();
        self.uris += 1;
        Ok(n)
    }
    fn local_count(&self, uri: u32) -> u32 {
        self.t.local_count(uri) + added(&self.locals, uri)
    }
    fn add_local(&mut self, uri: u32, _: &str) -> Result<u32> {
        let n = self.local_count(uri);
        bump(&mut self.locals, uri);
        Ok(n)
    }
    fn prefix_count(&self, uri: u32) -> u32 {
        self.t.prefix_count(uri) + added(&self.prefixes, uri)
    }
    fn add_prefix(&mut self, uri: u32, _: &str) -> Result<u32> {
        let n = self.prefix_count(uri);
        bump(&mut self.prefixes, uri);
        Ok(n)
    }
    fn values(&self) -> &SessionTables<'_> {
        self.t
    }
    // A list of strings can name a value it added earlier, so the
    // counts, and with them the widths of later hits, follow.
    fn add_value(&mut self, name: NameId, s: &str) -> Result<Option<ValueId>> {
        if self.t.keeps_value(s) {
            self.values += 1;
            if self.t.rules().get_local_partitions() {
                match self.local_values.iter_mut().find(|(n, _)| *n == name) {
                    Some((_, k)) => *k += 1,
                    None => self.local_values.push((name, 1)),
                }
            }
        }
        Ok(None)
    }
    fn global_value_count(&self) -> u32 {
        self.t.global_value_count_after(self.values)
    }
    fn local_value_count(&self, name: NameId) -> u32 {
        self.t.local_value_count(name) + self.local_added(name)
    }
    // A value added in this event has no text yet: its hit reads as an
    // empty literal. Only the bits read matter here.
    fn value_hit(
        &self,
        name: NameId,
        local: bool,
        n: u32,
    ) -> Option<ValueRead> {
        let count = if local {
            self.local_value_count(name)
        } else {
            self.global_value_count()
        };
        let t = self.t;
        let id = if local {
            t.local_values(name).and_then(|p| p.get(n))
        } else {
            t.global_value(n)
        };
        match id {
            Some(id) => Some(ValueRead::Hit(id)),
            None if n < count => Some(ValueRead::Literal(None)),
            None => None,
        }
    }
}

/// Single-pass [`ReadTables`] wrapper used on streaming input when
/// `!final_input`: delegates hits and value additions directly to
/// `SessionTables`, and signals `need_probe` only if an event tries to
/// add a new URI, local name, or prefix (so a subsequent `Truncated`
/// can never leave partial name-table mutations behind).
pub(crate) struct TryTables<'p, 'a> {
    t: &'p mut SessionTables<'a>,
    pub need_probe: bool,
}

impl<'p, 'a> TryTables<'p, 'a> {
    pub fn new(t: &'p mut SessionTables<'a>) -> Self {
        TryTables { t, need_probe: false }
    }
}

impl ReadTables for TryTables<'_, '_> {
    fn uri_count(&self) -> u32 {
        self.t.uri_count()
    }
    fn add_uri(&mut self, _: &str) -> Result<u32> {
        self.need_probe = true;
        Err(err(ErrorKind::Truncated, "probe needed for new URI"))
    }
    fn local_count(&self, uri: u32) -> u32 {
        self.t.local_count(uri)
    }
    fn add_local(&mut self, _: u32, _: &str) -> Result<u32> {
        self.need_probe = true;
        Err(err(ErrorKind::Truncated, "probe needed for new local name"))
    }
    fn prefix_count(&self, uri: u32) -> u32 {
        self.t.prefix_count(uri)
    }
    fn add_prefix(&mut self, _: u32, _: &str) -> Result<u32> {
        self.need_probe = true;
        Err(err(ErrorKind::Truncated, "probe needed for new prefix"))
    }
    fn values(&self) -> &SessionTables<'_> {
        self.t
    }
    fn add_value(&mut self, name: NameId, s: &str) -> Result<Option<ValueId>> {
        self.t.add_value(name, s)
    }
    // A value is added for good. One is safe: it ends its event. Each
    // further one could be cut off after the first was added.
    fn several_values(&mut self) -> Result<()> {
        self.need_probe = true;
        Err(err(ErrorKind::Truncated, "probe needed for several values"))
    }
}
