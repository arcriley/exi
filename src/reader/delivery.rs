// src/reader/delivery.rs
//
// Pulling events directly or from the queue
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use alloc::string::String;

use super::session::name;
use super::{Phase, Reader};
use crate::coding::names::ValueRead;
use crate::engine::{self, DVal, Decoded, err};
use crate::error::Position;
use crate::event::{Doctype, Event, EventMeta, NsDecl};
use crate::grammar::Terminal;
use crate::stream::Step;
use crate::strings::ValueId;
use crate::tables::SessionTables;
use crate::value::{OwnedValue, Value, ValueFlags};
use crate::{ErrorKind, NameId, Result};

/// A queued value.
#[derive(Debug, Default)]
pub(super) enum OutVal {
    #[default]
    None,
    /// A string value held in `SessionTables` /
    /// `GlobalStrings::values()`.
    Hit(ValueId),
    /// A string literal copied into `Reader::str_buf` (queued path).
    Lit(usize, usize),
    /// A non-string typed value or QName.
    Typed(OwnedValue),
}

impl OutVal {
    fn as_value<'a>(
        &'a self,
        t: &'a SessionTables<'_>,
        str_buf: &'a str,
    ) -> Value<'a> {
        match self {
            OutVal::None => Value::Str(""),
            OutVal::Hit(id) => Value::Str(t.global_value_text(*id)),
            OutVal::Lit(a, b) => Value::Str(&str_buf[*a..*b]),
            OutVal::Typed(v) => v.as_value(),
        }
    }
}

/// An event that must survive decoding subsequent events.
#[derive(Debug, Default)]
pub(super) enum Out {
    #[default]
    None,
    SD,
    ED,
    SE(NameId, Option<u32>),
    EE(NameId, Option<u32>),
    AT(NameId, Option<u32>, OutVal),
    CH(OutVal),
    NS(u32, u32, bool),
    CM(String),
    PI(String, String),
    DT(String, String, String, String),
    ER(String),
    SC,
}

/// A decoded value as the event carries it, avoiding `Box<str>`
/// allocations for string-table hits and single-event literals.
pub(super) fn out_val(
    t: &SessionTables<'_>,
    v: DVal,
    text: &str,
    str_buf: &mut String,
    can_pin_hit: bool,
) -> OutVal {
    match v {
        DVal::Str(r) => match r {
            ValueRead::Hit(id) | ValueRead::Literal(Some(id))
                if can_pin_hit =>
            {
                OutVal::Hit(id)
            }
            ValueRead::Hit(id) => {
                let s = t.global_value_text(id);
                let a = str_buf.len();
                str_buf.push_str(s);
                OutVal::Lit(a, str_buf.len())
            }
            ValueRead::Literal(_) => {
                let a = str_buf.len();
                str_buf.push_str(text);
                OutVal::Lit(a, str_buf.len())
            }
        },
        DVal::QName(id, p) => {
            OutVal::Typed(OwnedValue::QName(engine::owned_name(t, id, p)))
        }
        DVal::Nil(b) => OutVal::Typed(OwnedValue::Bool(b)),
        DVal::Typed(v) => OutVal::Typed(v),
        // A value still in its channel.
        DVal::None => OutVal::None,
    }
}

impl<'g, const N: usize> Reader<'g, N> {
    fn retain_event(&mut self) -> Out {
        let sess = self.sess.as_ref().unwrap();
        let dec = &mut self.dec;
        let str_buf = &mut self.str_buf;
        let can_pin_hit =
            sess.tables.rules().get_capacity().is_none() && !sess.st.in_sc();
        let value = |t: &SessionTables<'_>,
                     dec: &mut Decoded,
                     str_buf: &mut String|
         -> OutVal {
            out_val(
                t,
                core::mem::take(&mut dec.value),
                &dec.text,
                str_buf,
                can_pin_hit,
            )
        };
        let Some(term) = dec.term else { return Out::SD };
        match term {
            Terminal::SE(_) | Terminal::SeUri(_) | Terminal::SeAny => {
                let (id, p) = dec.name.unwrap();
                Out::SE(id, p)
            }
            Terminal::EE => {
                let (id, p) = dec.name.unwrap();
                Out::EE(id, p)
            }
            Terminal::AT(_) | Terminal::AtUri(_) | Terminal::AtAny => {
                let (id, p) = dec.name.unwrap();
                Out::AT(id, p, value(&sess.tables, dec, str_buf))
            }
            Terminal::CH => Out::CH(value(&sess.tables, dec, str_buf)),
            Terminal::NS => {
                let (u, p, l) = dec.ns.unwrap();
                Out::NS(u, p, l)
            }
            Terminal::ED => Out::ED,
            Terminal::SC => Out::SC,
            Terminal::CM | Terminal::PI | Terminal::DT | Terminal::ER => {
                let mut t = core::mem::take(&mut dec.texts).into_iter();
                let mut next = || t.next().unwrap_or_default();
                match term {
                    Terminal::CM => Out::CM(next()),
                    Terminal::PI => Out::PI(next(), next()),
                    Terminal::DT => Out::DT(next(), next(), next(), next()),
                    _ => Out::ER(next()),
                }
            }
        }
    }

    fn event_meta(&self, pos: Position) -> EventMeta {
        let sess = self.sess.as_ref();
        let mut depth = sess.map_or(0, |s| s.st.depth());
        if self.dec.term == Some(Terminal::SC) {
            // SC belongs to the element it follows; the grammars have
            // just moved that element aside, so it is not counted yet.
            depth += 1;
        }
        let lexical =
            sess.is_some_and(|s| s.st.lexical() && s.st.schema.is_some());
        let flags = if lexical
            && matches!(
                self.dec.term,
                Some(
                    Terminal::AT(_)
                        | Terminal::AtUri(_)
                        | Terminal::AtAny
                        | Terminal::CH
                )
            ) {
            ValueFlags::LEXICAL
        } else {
            ValueFlags::empty()
        };
        EventMeta { depth, position: pos, flags }
    }

    /// Adds a decoded event to the queue. With `Preserve.prefixes` an
    /// SE waits for its NS events: the one marked `local_element_ns`
    /// gives the element its prefix.
    fn enqueue(&mut self, out: Out, pos: Position) {
        let meta = self.event_meta(pos);
        let sess = self.sess.as_mut();
        let prefixes = sess.as_ref().is_some_and(|s| s.st.prefixes());
        if self.collecting {
            if let Out::NS(_, p, true) = out {
                if let Some((Out::SE(_, sp), _)) =
                    self.queue.get_mut(self.collect_at)
                {
                    *sp = Some(p);
                }
                if let Some(s) = sess {
                    if let Some(f) = s.st.stack.last_mut() {
                        f.prefix = Some(p);
                    }
                }
            }
            if !matches!(out, Out::NS(..)) {
                self.collecting = false;
            }
        }
        // Also an SE right after its parent's SE or NS events, which
        // ended the parent's wait above.
        if !self.collecting && prefixes && matches!(out, Out::SE(..)) {
            self.collecting = true;
            self.collect_at = self.queue.len();
        }
        self.queue.push_back((out, meta));
    }

    pub(super) fn fail(
        &mut self,
        e: crate::Error,
        pos: Position,
    ) -> crate::Error {
        self.poisoned = true;
        if e.position() == Position::default() { e.at(pos) } else { e }
    }

    pub(super) fn step(&mut self) -> Result<Step<'_>> {
        if self.poisoned {
            return Err(err(
                ErrorKind::State,
                "the reader is poisoned by an earlier error",
            ));
        }
        if self.queue.is_empty() {
            self.str_buf.clear();
        }
        let mut outer = false;
        let meta = loop {
            if !self.collecting {
                if self.can_release() {
                    if let Some((o, meta)) = self.queue.pop_front() {
                        self.popped();
                        self.depth_out = meta.depth;
                        if matches!(o, Out::SC) {
                            self.sc_collect = false;
                        } else {
                            outer = self.sc_collect;
                        }
                        self.out = o;
                        break meta;
                    }
                }
                if self.phase == Phase::End && self.queue.is_empty() {
                    return Ok(Step::End);
                }
            }
            let pos = self.position_now();
            if self.in_values() {
                // A block's structure is complete: its values next.
                if self.read_values().map_err(|e| self.fail(e, pos))? {
                    continue;
                }
                return Ok(Step::NeedInput);
            }
            match self.advance().map_err(|e| self.fail(e, pos))? {
                false => return Ok(Step::NeedInput),
                true if self.phase == Phase::End => self.collecting = false,
                true if self.suppress => self.suppress = false,
                true => {
                    let prefixes =
                        self.sess.as_ref().is_some_and(|s| s.st.prefixes());
                    if self.queue.is_empty()
                        && !self.collecting
                        && !self.blocks()
                        && !(prefixes
                            && matches!(
                                self.dec.term,
                                Some(
                                    Terminal::SE(_)
                                        | Terminal::SeUri(_)
                                        | Terminal::SeAny
                                        | Terminal::NS
                                )
                            ))
                    {
                        let meta = self.event_meta(pos);
                        self.depth_out = meta.depth;
                        self.events += 1;
                        return Ok(Step::Event(
                            self.sess.as_ref().unwrap().event(&self.dec),
                            meta,
                        ));
                    }
                    let out = self.retain_event();
                    let is_ed = matches!(out, Out::ED);
                    self.enqueue(out, pos);
                    self.after_enqueue(is_ed)
                        .map_err(|e| self.fail(e.at(pos), pos))?;
                }
            }
        };
        self.events += 1;
        let this: &Self = self;
        let s = this.sess.as_ref().ok_or_else(|| {
            err(ErrorKind::Internal, "an event without a session")
        })?;
        let t = &s.tables;
        let ev = match &this.out {
            Out::None => return Err(err(ErrorKind::Internal, "no event")),
            Out::SD => Event::StartDocument,
            Out::ED => Event::EndDocument,
            Out::SE(id, p) => Event::StartElement(name(t, outer, *id, *p)),
            Out::EE(id, p) => Event::EndElement(name(t, false, *id, *p)),
            Out::AT(id, p, v) => Event::Attribute(
                name(t, false, *id, *p),
                v.as_value(t, &this.str_buf),
            ),
            Out::CH(v) => Event::Characters(v.as_value(t, &this.str_buf)),
            Out::NS(u, p, l) => Event::Namespace(NsDecl {
                prefix: t.prefix_str_at(outer, *u, *p).unwrap_or(""),
                uri: t.uri_str_at(outer, *u).unwrap_or(""),
                local_element_ns: *l,
            }),
            Out::CM(c) => Event::Comment(c),
            Out::PI(target, data) => {
                Event::ProcessingInstruction { target, data }
            }
            Out::DT(n, p, sy, tx) => Event::Doctype(Doctype {
                name: n,
                public_id: p,
                system_id: sy,
                text: tx,
            }),
            Out::ER(n) => Event::EntityReference(n),
            Out::SC => Event::SelfContained,
        };
        Ok(Step::Event(ev, meta))
    }
}
