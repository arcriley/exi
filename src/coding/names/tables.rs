// src/coding/names/tables.rs
//
// Tables a reader uses
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! The string tables a reader looks names and values up in.

use super::*;

/// What the read functions need from session tables. Implemented by
/// [`SessionTables`]; readers also implement it with a view that only
/// counts additions, to try an event on input that may be incomplete
/// without changing the tables.
pub trait ReadTables {
    fn uri_count(&self) -> u32;
    fn add_uri(&mut self, s: &str) -> Result<u32>;
    fn local_count(&self, uri: u32) -> u32;
    fn add_local(&mut self, uri: u32, s: &str) -> Result<u32>;
    fn prefix_count(&self, uri: u32) -> u32;
    fn add_prefix(&mut self, uri: u32, s: &str) -> Result<u32>;
    fn values(&self) -> &SessionTables<'_>;
    fn add_value(
        &mut self,
        name: NameId,
        s: &str,
    ) -> Result<Option<crate::strings::ValueId>>;
    /// Called before one event adds more than one value (a list of
    /// strings). Tables that cannot take back an added value when a
    /// later one is cut off refuse.
    fn several_values(&mut self) -> Result<()> {
        Ok(())
    }
    /// Values in the global value partition.
    fn global_value_count(&self) -> u32 {
        self.values().global_value_count()
    }
    /// Numbers assigned in the local value partition of `name`.
    fn local_value_count(&self, name: NameId) -> u32 {
        self.values().local_value_count(name)
    }
    /// The value a hit names: local number `n` of `name`, or global
    /// number `n`.
    fn value_hit(
        &self,
        name: NameId,
        local: bool,
        n: u32,
    ) -> Option<ValueRead> {
        let t = self.values();
        let id = if local {
            t.local_values(name)?.get(n)
        } else {
            t.global_value(n)
        };
        id.map(ValueRead::Hit)
    }
}

impl ReadTables for SessionTables<'_> {
    fn uri_count(&self) -> u32 {
        SessionTables::uri_count(self)
    }
    fn add_uri(&mut self, s: &str) -> Result<u32> {
        SessionTables::add_uri(self, s)
    }
    fn local_count(&self, uri: u32) -> u32 {
        SessionTables::local_count(self, uri)
    }
    fn add_local(&mut self, uri: u32, s: &str) -> Result<u32> {
        SessionTables::add_local(self, uri, s)
    }
    fn prefix_count(&self, uri: u32) -> u32 {
        SessionTables::prefix_count(self, uri)
    }
    fn add_prefix(&mut self, uri: u32, s: &str) -> Result<u32> {
        SessionTables::add_prefix(self, uri, s)
    }
    fn values(&self) -> &SessionTables<'_> {
        self
    }
    fn add_value(
        &mut self,
        name: NameId,
        s: &str,
    ) -> Result<Option<crate::strings::ValueId>> {
        SessionTables::add_value(self, name, s)
    }
}
