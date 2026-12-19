// src/writer/wire.rs
//
// Matching productions and writing event codes, names and values
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use super::Writer;
#[cfg(feature = "compression")]
use crate::coding::body::BodyEncoder;
use crate::coding::{Encoder, Sink, names};
use crate::engine::{self, Prepared, WriteCode};
use crate::grammar::Terminal;
use crate::{Name, NameId, Result};

impl<'g, S: Sink> Writer<'g, S> {
    /// Writes the value of an AT or CH event, the last part of the
    /// event. With pre-compression and compression the value waits for
    /// the end of its block, and the block closes when it holds
    /// `blockSize` values (EXI §9.1).
    pub(super) fn value(
        &mut self,
        name: NameId,
        v: Prepared,
        prefixes: bool,
    ) -> Result<()> {
        let v = match v {
            _ if self.cfg.canonical => {
                crate::canonical::value(v, self.cfg.utc_time)
            }
            // As EXIficient: 24:00:00 is written as 00:00:00 of the
            // next day.
            Prepared::DateTime(d) if d.hour == 24 => {
                Prepared::DateTime(crate::canonical::hour_24(d))
            }
            v => v,
        };
        match &mut self.enc {
            #[cfg(feature = "compression")]
            BodyEncoder::Block(b) => {
                if b.defer(name, v, prefixes) {
                    b.close(&mut self.tables)?;
                }
                Ok(())
            }
            _ => engine::emit_value(
                &mut self.enc,
                &mut self.tables,
                name,
                &v,
                prefixes,
            ),
        }
    }

    pub(super) fn write_code(&mut self, matched: WriteCode) -> Result<()> {
        for (&part, width) in matched.code.parts().iter().zip(matched.widths) {
            self.enc.nbit(crate::coding::Channel::Structure, part, width)?;
        }
        Ok(())
    }

    pub(super) fn find(&self, t: Terminal) -> Result<Option<WriteCode>> {
        let table = self.st.table()?;
        Ok(table.matched(t))
    }

    /// The production for a name: SE or AT with the name, then its URI,
    /// then any name.
    pub(super) fn match_name(
        &mut self,
        uri: &str,
        local: &str,
        se: bool,
    ) -> Result<Option<(Terminal, WriteCode)>> {
        let table = self.st.table()?;
        #[cfg(feature = "std")]
        let id = self
            .st
            .schema
            .and_then(|_| self.cfg.grammars.set().name_id(uri, local));
        #[cfg(not(feature = "std"))]
        let id: Option<NameId> = None;
        let u = id.map(|n| n.uri).or_else(|| self.tables.find_uri_str(uri));
        if let Some(id) = id.or_else(|| {
            let owner =
                if se { None } else { self.st.stack.last().map(|f| f.name) };
            self.name_cache.find(&self.tables, owner, u?, local).map(|n| n.0)
        }) {
            let t = if se { Terminal::SE(id) } else { Terminal::AT(id) };
            if let Some(c) = table.matched(t) {
                return Ok(Some((t, c)));
            }
        }
        if let Some(u) = u {
            let t = if se { Terminal::SeUri(u) } else { Terminal::AtUri(u) };
            if let Some(c) = table.matched(t) {
                return Ok(Some((t, c)));
            }
        }
        let t = if se { Terminal::SeAny } else { Terminal::AtAny };
        Ok(table.matched(t).map(|c| (t, c)))
    }

    /// Writes the name part of an SE or AT event; returns its numbers.
    pub(super) fn write_name(
        &mut self,
        t: Terminal,
        n: Name<'_>,
    ) -> Result<(NameId, Option<u32>)> {
        let prefixes = self.st.prefixes();
        let id = match t {
            Terminal::SE(id) | Terminal::AT(id) => {
                if prefixes {
                    names::write_prefix(
                        &mut self.enc,
                        &self.tables,
                        id.uri,
                        n.prefix(),
                    )?;
                }
                id
            }
            Terminal::SeUri(u) | Terminal::AtUri(u) => {
                let local = names::write_local(
                    &mut self.enc,
                    &mut self.tables,
                    u,
                    n.local_name(),
                )?;
                if prefixes {
                    names::write_prefix(
                        &mut self.enc,
                        &self.tables,
                        u,
                        n.prefix(),
                    )?;
                }
                NameId { uri: u, local }
            }
            _ => names::write_name(
                &mut self.enc,
                &mut self.tables,
                n,
                prefixes,
            )?,
        };
        let p = if prefixes {
            n.prefix().and_then(|p| {
                (0..self.tables.prefix_count(id.uri))
                    .find(|i| self.tables.prefix_str(id.uri, *i) == Some(p))
            })
        } else {
            None
        };
        Ok((id, p))
    }

    /// The added production with terminal `t` and a code of `len`
    /// parts, in the current state (non-strict informed states).
    pub(super) fn find_added(
        &self,
        t: Terminal,
        len: u8,
    ) -> Result<Option<WriteCode>> {
        let table = self.st.table()?;
        Ok(table.matched_with_len(t, len))
    }
}
