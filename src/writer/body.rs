// src/writer/body.rs
//
// EXI body events and grammar transitions
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use alloc::vec::Vec;

use super::tag::is_xmlns;
use super::{DeviationKind, Pending, Writer, state, unencodable};
#[cfg(feature = "compression")]
use crate::coding::body::BodyEncoder;
use crate::coding::datatypes::write_string;
use crate::coding::{Encoder, Sink};
use crate::engine::{self, Prepared, Slot, Top, WriteCode, err};
use crate::event::{Event, NsDecl};
use crate::grammar::Terminal;
use crate::tables::NameCache;
use crate::{ErrorKind, Name, NameId, Preserve, Result, Sequence, Value};

impl<'g, S: Sink> Writer<'g, S> {
    pub(super) fn handle_event(&mut self, ev: &Event<'_>) -> Result<()> {
        match ev {
            Event::StartDocument => {
                if self.started {
                    return Err(state("StartDocument after other events"));
                }
                self.start()
            }
            Event::EndDocument => self.end_doc(),
            _ => {
                self.start()?;
                if self.st.top == Top::Done {
                    return Err(state("event after EndDocument"));
                }
                self.events += 1;
                self.frame_ready = false;
                self.body(ev)
            }
        }
    }

    pub(super) fn start_production(
        &mut self,
        n: Name<'_>,
    ) -> Result<(Terminal, WriteCode)> {
        self.commit()?;
        if self.st.stack.is_empty() && self.st.top == Top::End {
            return Err(state("a second document element"));
        }
        let (term, code) =
            self.match_name(n.uri(), n.local_name(), true)?.ok_or_else(
                || unencodable("no production for this element here"),
            )?;
        self.st.check_depth()?;
        Ok((term, code))
    }

    fn write_characters(
        &mut self,
        code: WriteCode,
        name: NameId,
        prepared: Prepared,
    ) -> Result<()> {
        self.write_code(code)?;
        self.value(name, prepared, false)?;
        self.st.on_ch(code.code)
    }

    fn body(&mut self, ev: &Event<'_>) -> Result<()> {
        match *ev {
            Event::StartElement(n) => {
                let (term, code) = self.start_production(n)?;
                let decl = if self.cfg.options.strict() {
                    let id = match term {
                        Terminal::SE(id) => id,
                        _ => self.tables.find_name(n.uri(), n.local_name())
                            .unwrap_or(NameId { uri: u32::MAX, local: u32::MAX }),
                    };
                    self.st.child_for(term, code.code, id)
                } else {
                    None
                };
                self.pending = Some(Pending {
                    name: (!matches!(term, Terminal::SE(_)) || self.st.prefixes()
                        || self.cfg.options.self_contained()).then(|| n.to_owned()),
                    term,
                    code,
                    decl,
                    ns: Vec::new(),
                    attrs: core::mem::take(&mut self.spare_attrs),
                });
                Ok(())
            }
            Event::Attribute(n, v) => {
                if let Some(prefix) = is_xmlns(n) {
                    let uri = engine::lexical_string(&v)?;
                    return self.body(&Event::Namespace(NsDecl {
                        prefix,
                        uri: &uri,
                        local_element_ns: false,
                    }));
                }
                if let Some(p) = &self.pending {
                    self.check_pending_attr(p, n, &v)?;
                    let owned = (n.to_owned(), v.to_owned());
                    self.pending
                        .as_mut()
                        .expect("checked above")
                        .attrs
                        .push(owned);
                    return Ok(());
                }
                if self.in_start && !self.st.stack.is_empty() {
                    return self.write_attr(n, &v);
                }
                Err(state("attribute after content, or outside an element"))
            }
            Event::Namespace(ns) => {
                if let Some(p) = &mut self.pending {
                    p.ns.push((ns.prefix.into(), ns.uri.into()));
                    return Ok(());
                }
                if self.in_start && !self.st.stack.is_empty() {
                    self.bindings.push((
                        ns.prefix.into(),
                        ns.uri.into(),
                        self.st.depth(),
                    ));
                    if self.st.prefixes() {
                        // As in a buffered start tag: the first NS
                        // event for the element's own prefix and URI.
                        let local =
                            self.unmarked.as_ref().is_some_and(|(p, u)| {
                                p == ns.prefix && u == ns.uri
                            });
                        if local {
                            self.unmarked = None;
                        }
                        return self.write_ns(ns.prefix, ns.uri, local);
                    }
                    return Ok(());
                }
                Err(state(
                    "namespace declaration after content, or outside an element",
                ))
            }
            Event::Characters(v) => {
                self.commit()?;
                if self.st.stack.is_empty() {
                    return Err(state(
                        "character data outside the document element",
                    ));
                }
                let code = match self.find(Terminal::CH)? {
                    Some(c) => c,
                    // Rule 8: indentation in element-only content.
                    None if self.st.schema.is_some() && is_whitespace(&v) => {
                        return Ok(());
                    }
                    None => {
                        return Err(unencodable(
                            "no production for character data here",
                        ));
                    }
                };
                let slot = self.st.ch_slot(code.code);
                let (code, prepared) =
                    match engine::prepare(self.st.schema, slot, &v) {
                        Ok(p) => (code, p),
                        // Not strict: a value its type cannot hold goes
                        // as CH [untyped value].
                        Err(e)
                            if e.kind() == ErrorKind::Unencodable
                                && self.informed_non_strict() =>
                        {
                            let c =
                                self.find_added(Terminal::CH, 2)?.ok_or(e)?;
                            (c, engine::prepare(None, Slot::Str, &v)?)
                        }
                        Err(e) => return Err(e),
                    };
                let name = self.st.stack.last().expect("checked above").name;
                self.deviated(DeviationKind::Text, code.code, None);
                self.write_characters(code, name, prepared)?;
                self.in_start = false;
                Ok(())
            }
            Event::EndElement(n) => {
                self.commit()?;
                let f = *self.st.stack.last().ok_or_else(|| {
                    state("end_element with no element open")
                })?;
                if !(n.uri().is_empty() && n.local_name().is_empty())
                    && !n.is(
                        self.tables.uri_str(f.name.uri).unwrap_or(""),
                        self.tables
                            .local_str(f.name.uri, f.name.local)
                            .unwrap_or(""),
                    )
                {
                    return Err(state(
                        "EndElement names another element than the open one",
                    ));
                }
                let mut end = self.find(Terminal::EE)?;
                if end.is_none() && self.st.schema.is_some() {
                    if let Some(code) = self.find(Terminal::CH)? {
                        // Rule 9: supply an empty value if CH leads to
                        // EE.
                        let slot = self.st.ch_slot(code.code);
                        let prepared = engine::prepare(
                            self.st.schema,
                            slot,
                            &Value::Str(""),
                        )?;
                        if !self.st.can_end_after_characters(code.code) {
                            return Err(unencodable(
                                "the element cannot end here",
                            ));
                        }
                        self.write_characters(code, f.name, prepared)?;
                        end = self.find(Terminal::EE)?;
                    }
                }
                let code = end.ok_or_else(|| {
                    unencodable("the element cannot end here")
                })?;
                self.deviated(DeviationKind::EarlyEnd, code.code, None);
                self.write_code(code)?;
                self.st.on_ee(code.code)?;
                if self.st.stack.is_empty() && self.st.in_sc() {
                    // The self-contained element ended: its fragment's
                    // ED, then back outside.
                    let ed = self.find(Terminal::ED)?.ok_or_else(|| {
                        err(ErrorKind::Internal, "no ED production")
                    })?;
                    self.write_code(ed)?;
                    self.enc.align()?;
                    self.tables.end_self_contained()?;
                    self.name_cache = NameCache::new();
                    self.st.end_sc()?;
                }
                let depth = self.st.depth();
                self.bindings.retain(|(_, _, d)| *d <= depth);
                self.in_start = false;
                if self.st.stack.is_empty()
                    && self.cfg.sequence == Sequence::Frames
                {
                    self.frame_ready = true;
                }
                Ok(())
            }
            Event::Comment(text) => {
                self.misc(Terminal::CM, Preserve::COMMENTS, &[text])
            }
            Event::ProcessingInstruction { target, data } => {
                self.misc(Terminal::PI, Preserve::PIS, &[target, data])
            }
            Event::Doctype(d) => self.misc(
                Terminal::DT,
                Preserve::DTD,
                &[d.name, d.public_id, d.system_id, d.text],
            ),
            Event::EntityReference(name) => {
                self.misc(Terminal::ER, Preserve::DTD, &[name])
            }
            Event::SelfContained => {
                if !self.cfg.options.self_contained() {
                    return Ok(());
                }
                let p = self.pending.as_ref().ok_or_else(|| {
                    state("SelfContained must follow StartElement")
                })?;
                if !p.ns.is_empty() || !p.attrs.is_empty() {
                    return Err(state(
                        "SelfContained must come before namespaces and attributes",
                    ));
                }
                let name = p.name.clone().expect("SC keeps the element name");
                self.commit()?;
                let code = self.find(Terminal::SC)?.ok_or_else(|| {
                    err(ErrorKind::Internal, "no SC production")
                })?;
                self.write_code(code)?;
                // The element again, as a fragment coded from fresh
                // tables and grammars.
                self.enc.align()?;
                self.tables.begin_self_contained();
                self.name_cache = NameCache::new();
                self.st.begin_sc();
                self.body(&Event::StartElement(name.as_name()))
            }
            Event::StartDocument | Event::EndDocument => {
                Err(err(ErrorKind::Internal, "handled before body"))
            }
        }
    }

    /// CM, PI, DT, ER: dropped when the options do not keep them.
    fn misc(
        &mut self,
        t: Terminal,
        flag: Preserve,
        texts: &[&str],
    ) -> Result<()> {
        if !self.cfg.options.preserve().contains(flag) {
            return Ok(());
        }
        self.commit()?;
        let code = self
            .find(t)?
            .ok_or_else(|| unencodable("no production for this event here"))?;
        self.write_code(code)?;
        for s in texts {
            write_string(&mut self.enc, crate::coding::Channel::Structure, s)?;
        }
        self.st.on_misc(t, code.code)?;
        if t != Terminal::NS && !self.st.stack.is_empty() {
            self.in_start = false;
        }
        Ok(())
    }

    pub(super) fn end_doc(&mut self) -> Result<()> {
        if self.cfg.canonical {
            self.flush_text(&Event::EndDocument)?;
        }
        self.start()?;
        self.commit()?;
        if !self.st.stack.is_empty() {
            return Err(state("end_document while elements are open"));
        }
        if self.st.top == Top::Done {
            return Err(state("end_document twice"));
        }
        if !self.cfg.options.fragment() && self.st.top != Top::End {
            return Err(state("end_document before the document element"));
        }
        let code = self
            .find(Terminal::ED)?
            .ok_or_else(|| err(ErrorKind::Internal, "no ED production"))?;
        self.write_code(code)?;
        self.st.on_ed();
        self.enc.align()?;
        #[cfg(feature = "compression")]
        if let BodyEncoder::Block(b) = &mut self.enc {
            b.close(&mut self.tables)?;
        }
        self.enc.flush()?;
        if self.cfg.sequence == Sequence::Frames {
            self.enc.sink_mut().push_frame()?;
        }
        Ok(())
    }
}

/// All XML whitespace (space, tab, line feed, carriage return), or
/// empty.
fn is_whitespace(v: &Value<'_>) -> bool {
    matches!(v, Value::Str(s) if s.bytes().all(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r')))
}
