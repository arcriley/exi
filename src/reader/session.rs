// src/reader/session.rs
//
// Grammar transitions and borrowed events for one EXI stream
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use alloc::string::String;
use alloc::vec::Vec;

use crate::engine::{self, DVal, Decoded, Slot, State, err};
use crate::event::{Doctype, Event};
use crate::grammar::Terminal;
use crate::name::{GlobalName, Name};
use crate::tables::SessionTables;
use crate::value::Value;
use crate::{ErrorKind, NameId, Result};

pub(super) struct Session<'g> {
    pub(super) st: State<'g>,
    pub(super) tables: SessionTables<'g>,
    /// Namespace declarations in scope: depth, prefix, URI. A lexical
    /// xsi:type resolves its prefix with them.
    pub(super) ns: Vec<(u32, String, String)>,
}

impl Session<'_> {
    /// The URI and local name of a lexical xsi:type: an unbound prefix
    /// leaves the URI empty and the whole text as the local name (EXI
    /// §8.5.4.4.1).
    fn resolve<'s>(&'s self, text: &'s str) -> (&'s str, &'s str) {
        let text = text.trim();
        let (prefix, local) = text.split_once(':').unwrap_or(("", text));
        let uri = match prefix {
            "xml" => "http://www.w3.org/XML/1998/namespace",
            _ => self
                .ns
                .iter()
                .rev()
                .find(|b| b.1 == prefix)
                .map_or("", |b| b.2.as_str()),
        };
        if uri.is_empty() && !prefix.is_empty() {
            return ("", text);
        }
        (uri, local)
    }

    /// Commit a complete production. The popped frame supplies the end
    /// name.
    pub(super) fn apply(&mut self, dec: &mut Decoded) -> Result<()> {
        let term = dec.term.expect("decoded terminal");
        if let Some(next) = dec.value_next {
            return self.st.follow_value(next, term != Terminal::CH);
        }
        let code = dec.code.expect("decoded event code");
        match term {
            Terminal::SE(_) | Terminal::SeUri(_) | Terminal::SeAny => {
                let (id, p) = dec.name.unwrap();
                self.st.on_se(term, code, id, p)?;
            }
            Terminal::AT(_) | Terminal::AtUri(_) | Terminal::AtAny => {
                let (id, _) = dec.name.unwrap();
                match dec.slot {
                    Some(Slot::Nil) => {
                        let DVal::Nil(b) = dec.value else {
                            return Err(err(
                                ErrorKind::Internal,
                                "nil value expected",
                            ));
                        };
                        self.st.on_xsi_nil(b)?;
                    }
                    Some(Slot::NilText) => {
                        let DVal::Str(r) = &dec.value else {
                            return Err(err(
                                ErrorKind::Internal,
                                "nil text expected",
                            ));
                        };
                        let s = engine::value_str(&self.tables, r, &dec.text);
                        let b = crate::lexical::parse_bool(s)
                            .map(|x| x.0)
                            .ok_or_else(|| {
                                err(
                                    ErrorKind::Grammar,
                                    "xsi:nil is not a Boolean",
                                )
                            })?;
                        self.st.on_xsi_nil(b)?;
                    }
                    Some(slot @ (Slot::TypeName | Slot::QName)) => {
                        let DVal::QName(tid, _) = dec.value else {
                            return Err(err(
                                ErrorKind::Internal,
                                "type name expected",
                            ));
                        };
                        let uri = self.tables.uri_str(tid.uri).unwrap_or("");
                        let local = self
                            .tables
                            .local_str(tid.uri, tid.local)
                            .unwrap_or("");
                        let ty = self.st.xsi_type(
                            slot, uri, local, ErrorKind::Grammar,
                        )?;
                        self.st.on_xsi_type(term, code, ty)?;
                    }
                    Some(Slot::TypeText) => {
                        let DVal::Str(r) = &dec.value else {
                            return Err(err(
                                ErrorKind::Internal,
                                "type text expected",
                            ));
                        };
                        let text =
                            engine::value_str(&self.tables, r, &dec.text);
                        let (uri, local) = self.resolve(text);
                        let ty = self.st.xsi_type(
                            Slot::TypeText,
                            uri,
                            local,
                            ErrorKind::Grammar,
                        )?;
                        self.st.on_xsi_type(term, code, ty)?;
                    }
                    _ => self.st.on_at(term, code, id)?,
                }
            }
            Terminal::CH => self.st.on_ch(code)?,
            Terminal::EE => {
                let f = self.st.on_ee(code)?;
                dec.name = Some((f.name, f.prefix));
                let depth = self.st.depth();
                while self.ns.last().is_some_and(|b| b.0 > depth) {
                    self.ns.pop();
                }
            }
            Terminal::NS => {
                let (u, p, _) =
                    dec.ns.ok_or_else(|| err(ErrorKind::Internal, "NS"))?;
                let uri = self.tables.uri_str(u).unwrap_or("").into();
                let prefix = self.tables.prefix_str(u, p).unwrap_or("").into();
                self.ns.push((self.st.depth(), prefix, uri));
                self.st.on_misc(term, code)?;
            }
            Terminal::ED => {
                self.ns.clear();
                self.st.on_ed();
            }
            Terminal::SC => {
                self.tables.begin_self_contained();
                self.st.begin_sc();
            }
            _ => self.st.on_misc(term, code)?,
        }
        Ok(())
    }

    pub(super) fn event<'a>(&'a self, dec: &'a Decoded) -> Event<'a> {
        let t = &self.tables;
        let current = || {
            let (id, p) = dec.name.unwrap();
            name(t, false, id, p)
        };
        let value = || match &dec.value {
            DVal::Str(r) => Value::Str(engine::value_str(t, r, &dec.text)),
            DVal::Typed(v) => v.as_value(),
            DVal::Nil(b) => Value::Bool(*b),
            DVal::QName(id, p) => {
                let n = Name::new(
                    t.uri_str(id.uri).unwrap_or(""),
                    t.local_str(id.uri, id.local).unwrap_or(""),
                );
                Value::QName(match p.and_then(|p| t.prefix_str(id.uri, p)) {
                    Some(p) => n.with_prefix(p),
                    None => n,
                })
            }
            DVal::None => unreachable!("deferred value outside a block"),
        };
        let Some(term) = dec.term else { return Event::StartDocument };
        let text = &dec.texts;
        match term {
            Terminal::SE(_) | Terminal::SeUri(_) | Terminal::SeAny => {
                Event::StartElement(current())
            }
            Terminal::AT(_) | Terminal::AtUri(_) | Terminal::AtAny => {
                Event::Attribute(current(), value())
            }
            Terminal::CH => Event::Characters(value()),
            Terminal::EE => Event::EndElement(current()),
            Terminal::ED => Event::EndDocument,
            Terminal::SC => Event::SelfContained,
            Terminal::NS => {
                unreachable!("namespace follows a buffered start element")
            }
            Terminal::CM => Event::Comment(&text[0]),
            Terminal::PI => Event::ProcessingInstruction {
                target: &text[0],
                data: &text[1],
            },
            Terminal::ER => Event::EntityReference(&text[0]),
            Terminal::DT => Event::Doctype(Doctype {
                name: &text[0],
                public_id: &text[1],
                system_id: &text[2],
                text: &text[3],
            }),
        }
    }
}

pub(super) fn name<'a>(
    t: &'a SessionTables<'_>,
    outer: bool,
    id: NameId,
    prefix: Option<u32>,
) -> Name<'a> {
    let (uid, u, lid, l) = t.resolve_name_at(outer, id);
    let n = Name::new(u, l);
    // The empty prefix is the default namespace: no prefix.
    let n = match prefix.and_then(|p| t.prefix_str_at(outer, id.uri, p)) {
        Some(p) if !p.is_empty() => n.with_prefix(p),
        _ => n,
    };
    match (uid, lid) {
        (Some(uri), Some(local)) => n
            .with_ids(Some(id), Some(GlobalName { uri, local }))
            .with_pool(t.global_ref()),
        _ => n.with_ids(Some(id), None),
    }
}
