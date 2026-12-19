// src/capi/imp/events.rs
//
// Event storage and conversion between C and Rust
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use crate::event::{Doctype, Event, NsDecl};
use crate::name::Name;
use crate::value::{
    BinaryKind, DateTime, DateTimeKind, Decimal, Float, OwnedValue, Value,
};
use std::vec::Vec;

use super::*;

/// Storage for one event's C view, valid until the next call.
///
/// Strings and binary values are copied into buffers kept from event to
/// event: once they have grown, an event allocates nothing. Each copy
/// has its own buffer, so a later copy never moves an earlier one; the
/// pointers stay valid until `clear`. `Scratch` itself lives on the
/// heap (in the reader, or boxed by the DOM), so `ns` keeps its address
/// too.
pub(in crate::capi) struct Scratch {
    buffers: Vec<Vec<u8>>,
    used: usize,
    values: Vec<Vec<exi_value>>,
    ns: exi_nsdecl,
}

impl Default for Scratch {
    fn default() -> Self {
        let none = exi_str { ptr: core::ptr::null(), len: 0 };
        Scratch {
            buffers: Vec::new(),
            used: 0,
            values: Vec::new(),
            ns: exi_nsdecl {
                prefix: none,
                uri: none,
                local_element_ns: 0,
                _pad: 0,
            },
        }
    }
}

impl Scratch {
    pub fn clear(&mut self) {
        self.used = 0;
        self.values.clear();
    }

    /// A copy of `b` in the next free buffer, with `nul` after it.
    fn copy(&mut self, b: &[u8], nul: bool) -> *const u8 {
        if self.used == self.buffers.len() {
            self.buffers.push(Vec::new());
        }
        let buf = &mut self.buffers[self.used];
        self.used += 1;
        buf.clear();
        buf.extend_from_slice(b);
        if nul {
            buf.push(0);
        }
        buf.as_ptr()
    }

    /// A NUL-terminated copy.
    pub fn str(&mut self, s: &str) -> exi_str {
        let ptr = self.copy(s.as_bytes(), true).cast::<c_char>();
        exi_str { ptr, len: s.len() }
    }

    pub fn name(&mut self, n: Name<'_>) -> exi_name {
        let (uri_id, local_id) =
            n.id().map_or((EXI_NO_ID, EXI_NO_ID), |i| (i.uri, i.local));
        let (global_uri, global_local) =
            n.global().map_or((EXI_NO_ID, EXI_NO_ID), |g| {
                (g.uri.index(), g.local.index())
            });
        exi_name {
            uri: self.str(n.uri()),
            local: self.str(n.local_name()),
            prefix: self.str(n.prefix().unwrap_or("")),
            uri_id,
            local_id,
            global_uri,
            global_local,
        }
    }

    pub fn value(&mut self, v: Value<'_>, lexical: bool) -> exi_value {
        // SAFETY: every union member is plain data; zero is a valid
        // value of each.
        let mut out: exi_value = unsafe { core::mem::zeroed() };
        if lexical {
            out.flags |= EXI_VF_LEXICAL;
        }
        match v {
            Value::Str(s) => {
                out.r#type = EXI_V_STRING;
                out.text = self.str(s);
            }
            Value::Bool(b) | Value::BoolDigit(b) => {
                out.r#type = EXI_V_BOOL;
                out.u.boolean = b as i32;
                if matches!(v, Value::BoolDigit(_)) {
                    out.flags |= EXI_VF_BOOL_DIGIT;
                }
            }
            Value::Int(i) => {
                out.r#type = EXI_V_INT;
                out.u.integer = i;
            }
            Value::BigInt(s) => {
                out.r#type = EXI_V_INT;
                out.flags |= EXI_VF_TEXT_ONLY;
                out.text = self.str(s);
            }
            Value::Decimal(d) => {
                out.r#type = EXI_V_DECIMAL;
                out.u.dec = exi_decimal {
                    negative: d.negative as u32,
                    fraction_digits: d.fraction_digits as u32,
                    integral: d.integral,
                    fraction: d.fraction,
                };
            }
            Value::BigDecimal(s) => {
                out.r#type = EXI_V_DECIMAL;
                out.flags |= EXI_VF_TEXT_ONLY;
                out.text = self.str(s);
            }
            Value::Float(f) => {
                out.r#type = EXI_V_FLOAT;
                out.u.flt = exi_float {
                    mantissa: f.mantissa,
                    exponent: f.exponent as i32,
                    _pad: 0,
                };
            }
            Value::Binary(b, kind) => {
                out.r#type = EXI_V_BINARY;
                if kind == BinaryKind::Hex {
                    out.flags |= EXI_VF_HEX;
                }
                out.u.binary =
                    exi_bytes { ptr: self.copy(b, false), len: b.len() };
            }
            Value::DateTime(d) => {
                out.r#type = EXI_V_DATETIME;
                out.u.datetime = datetime_to(&d);
            }
            Value::QName(n) => {
                out.r#type = EXI_V_QNAME;
                out.u.qname = self.name(n);
            }
            Value::List(items) => {
                out.r#type = EXI_V_LIST;
                let list: Vec<exi_value> =
                    items.iter().map(|x| self.value(x, false)).collect();
                out.u.list =
                    exi_list { items: list.as_ptr(), count: list.len() };
                self.values.push(list);
            }
            Value::Enum { ordinal, text } => {
                out.r#type = EXI_V_ENUM;
                out.u.enum_ordinal = ordinal;
                out.text = self.str(text);
            }
        }
        out
    }
}

const KINDS: [(u32, DateTimeKind); 8] = [
    (EXI_DATETIME_G_YEAR, DateTimeKind::GYear),
    (EXI_DATETIME_G_YEAR_MONTH, DateTimeKind::GYearMonth),
    (EXI_DATETIME_DATE, DateTimeKind::Date),
    (EXI_DATETIME_DATE_TIME, DateTimeKind::DateTime),
    (EXI_DATETIME_G_MONTH, DateTimeKind::GMonth),
    (EXI_DATETIME_G_MONTH_DAY, DateTimeKind::GMonthDay),
    (EXI_DATETIME_G_DAY, DateTimeKind::GDay),
    (EXI_DATETIME_TIME, DateTimeKind::Time),
];

fn datetime_to(d: &DateTime) -> exi_datetime {
    exi_datetime {
        kind: KINDS
            .iter()
            .find(|(_, kind)| *kind == d.kind)
            .map_or(0, |(code, _)| *code),
        tz_minutes: d.tz_minutes.unwrap_or(0) as i32,
        year: d.year,
        month: d.month,
        day: d.day,
        hour: d.hour,
        minute: d.minute,
        second: d.second,
        has_tz: d.tz_minutes.is_some() as u8,
        has_frac: d.fraction.is_some() as u8,
        _pad: 0,
        frac_digits: d.fraction.map_or(0, |(_, n)| n as u32),
        frac: d.fraction.map_or(0, |(v, _)| v),
    }
}

fn datetime_from(c: &exi_datetime) -> Option<DateTime> {
    let &(_, kind) = KINDS.iter().find(|(code, _)| *code == c.kind)?;
    Some(DateTime {
        kind,
        year: c.year,
        month: c.month,
        day: c.day,
        hour: c.hour,
        minute: c.minute,
        second: c.second,
        fraction: match c.has_frac {
            0 => None,
            _ => Some((c.frac, u8::try_from(c.frac_digits).ok()?)),
        },
        tz_minutes: match c.has_tz {
            0 => None,
            _ => Some(i16::try_from(c.tz_minutes).ok()?),
        },
    })
}

/// Fills the C view of `ev`.
pub(in crate::capi) fn event_to(
    sc: &mut Scratch,
    ev: &Event<'_>,
    depth: u32,
    lexical: bool,
) -> exi_event {
    // SAFETY: plain data; zero is valid for every field.
    let mut out: exi_event = unsafe { core::mem::zeroed() };
    out.depth = depth;
    let text = |sc: &mut Scratch, s: &str| {
        // SAFETY: as above.
        let mut v: exi_value = unsafe { core::mem::zeroed() };
        v.r#type = EXI_V_STRING;
        v.text = sc.str(s);
        v
    };
    match *ev {
        Event::StartDocument => out.r#type = EXI_EV_SD,
        Event::EndDocument => out.r#type = EXI_EV_ED,
        Event::StartElement(n) => {
            out.r#type = EXI_EV_SE;
            out.name = sc.name(n);
        }
        Event::EndElement(n) => {
            out.r#type = EXI_EV_EE;
            out.name = sc.name(n);
        }
        Event::Attribute(n, v) => {
            out.r#type = EXI_EV_AT;
            out.name = sc.name(n);
            out.value = sc.value(v, lexical);
        }
        Event::Characters(v) => {
            out.r#type = EXI_EV_CH;
            out.value = sc.value(v, lexical);
        }
        Event::Namespace(ns) => {
            out.r#type = EXI_EV_NS;
            sc.ns = exi_nsdecl {
                prefix: sc.str(ns.prefix),
                uri: sc.str(ns.uri),
                local_element_ns: ns.local_element_ns as u32,
                _pad: 0,
            };
            out.ns = &sc.ns;
            out.ns_count = 1;
        }
        Event::Comment(c) => {
            out.r#type = EXI_EV_CM;
            out.value = text(sc, c);
        }
        Event::ProcessingInstruction { target, data } => {
            out.r#type = EXI_EV_PI;
            out.name.local = sc.str(target);
            out.value = text(sc, data);
        }
        Event::Doctype(d) => {
            out.r#type = EXI_EV_DT;
            out.name.local = sc.str(d.name);
            out.pubid = sc.str(d.public_id);
            out.sysid = sc.str(d.system_id);
            out.value = text(sc, d.text);
        }
        Event::EntityReference(n) => {
            out.r#type = EXI_EV_ER;
            out.name.local = sc.str(n);
        }
        Event::SelfContained => out.r#type = EXI_EV_SC,
    }
    out
}

/// An event from its C form.
///
/// # Safety
///
/// Every string and pointer of `ev` its type uses is valid.
pub(in crate::capi) unsafe fn with_event<T>(
    ev: &exi_event,
    f: impl FnOnce(&Event<'_>) -> T,
) -> Option<T> {
    // SAFETY: the caller guarantees the strings.
    let s = |x: exi_str| unsafe { str_of(x) };
    let name = |n: &exi_name| -> Option<Name<'_>> {
        let nm = Name::new(s(n.uri)?, s(n.local)?);
        let p = s(n.prefix)?;
        Some(if p.is_empty() { nm } else { nm.with_prefix(p) })
    };
    let e = match ev.r#type {
        EXI_EV_SD => Event::StartDocument,
        EXI_EV_ED => Event::EndDocument,
        EXI_EV_SE => Event::StartElement(name(&ev.name)?),
        EXI_EV_EE => Event::EndElement(name(&ev.name)?),
        EXI_EV_AT | EXI_EV_CH => {
            // SAFETY: as above.
            let owned = unsafe { value_from(&ev.value) }?;
            let v = owned.as_value();
            let e = if ev.r#type == EXI_EV_AT {
                Event::Attribute(name(&ev.name)?, v)
            } else {
                Event::Characters(v)
            };
            return Some(f(&e));
        }
        EXI_EV_NS => {
            if ev.ns.is_null() || ev.ns_count != 1 {
                return None;
            }
            // SAFETY: the caller guarantees `ns`.
            let d = unsafe { &*ev.ns };
            Event::Namespace(NsDecl {
                prefix: s(d.prefix)?,
                uri: s(d.uri)?,
                local_element_ns: d.local_element_ns != 0,
            })
        }
        EXI_EV_CM => Event::Comment(s(ev.value.text)?),
        EXI_EV_PI => Event::ProcessingInstruction {
            target: s(ev.name.local)?,
            data: s(ev.value.text)?,
        },
        EXI_EV_DT => Event::Doctype(Doctype {
            name: s(ev.name.local)?,
            public_id: s(ev.pubid)?,
            system_id: s(ev.sysid)?,
            text: s(ev.value.text)?,
        }),
        EXI_EV_ER => Event::EntityReference(s(ev.name.local)?),
        EXI_EV_SC => Event::SelfContained,
        _ => return None,
    };
    Some(f(&e))
}

/// # Safety
///
/// The pointers and strings `v`'s type uses are valid.
pub(in crate::capi) unsafe fn value_from(v: &exi_value) -> Option<OwnedValue> {
    // SAFETY: the caller guarantees the strings.
    let text = || unsafe { str_of(v.text) };
    let text_only = v.flags & EXI_VF_TEXT_ONLY != 0;
    // SAFETY: `type` selects the member the caller set.
    Some(unsafe {
        match v.r#type {
            EXI_V_NONE | EXI_V_STRING => OwnedValue::Str(text()?.into()),
            EXI_V_BOOL if v.flags & EXI_VF_BOOL_DIGIT != 0 => {
                OwnedValue::BoolDigit(v.u.boolean != 0)
            }
            EXI_V_BOOL => OwnedValue::Bool(v.u.boolean != 0),
            EXI_V_INT if text_only => OwnedValue::BigInt(text()?.into()),
            EXI_V_INT => OwnedValue::Int(v.u.integer),
            EXI_V_DECIMAL if text_only => {
                OwnedValue::BigDecimal(text()?.into())
            }
            EXI_V_DECIMAL => {
                let d = v.u.dec;
                OwnedValue::Decimal(Decimal::new(
                    d.negative != 0,
                    d.integral,
                    d.fraction,
                    u8::try_from(d.fraction_digits).ok()?,
                ))
            }
            EXI_V_FLOAT => OwnedValue::Float(Float {
                mantissa: v.u.flt.mantissa,
                exponent: i16::try_from(v.u.flt.exponent).ok()?,
            }),
            EXI_V_BINARY => {
                let b = v.u.binary;
                let data: &[u8] = if b.len == 0 {
                    &[]
                } else {
                    core::slice::from_raw_parts(b.ptr, b.len)
                };
                OwnedValue::Binary(
                    data.into(),
                    if v.flags & EXI_VF_HEX != 0 {
                        BinaryKind::Hex
                    } else {
                        BinaryKind::Base64
                    },
                )
            }
            EXI_V_DATETIME => {
                OwnedValue::DateTime(datetime_from(&v.u.datetime)?)
            }
            EXI_V_QNAME => {
                let n = v.u.qname;
                let on =
                    crate::OwnedName::new(str_of(n.uri)?, str_of(n.local)?);
                let p = str_of(n.prefix)?;
                OwnedValue::QName(if p.is_empty() {
                    on
                } else {
                    on.with_prefix(p)
                })
            }
            EXI_V_LIST => {
                let l = v.u.list;
                let items: &[exi_value] = if l.count == 0 {
                    &[]
                } else {
                    core::slice::from_raw_parts(l.items, l.count)
                };
                OwnedValue::List(
                    items
                        .iter()
                        .map(|x| value_from(x))
                        .collect::<Option<Vec<_>>>()?,
                )
            }
            EXI_V_ENUM => OwnedValue::Enum {
                ordinal: v.u.enum_ordinal,
                text: text()?.into(),
            },
            _ => return None,
        }
    })
}

#[cfg(test)]
mod event_tests {
    use super::*;
    use crate::OwnedEvent;

    include!("../../../tests/support/cases.rs");

    fn round_trip(event: Event<'_>) {
        let mut scratch = Scratch::default();
        let wire = event_to(&mut scratch, &event, 3, false);
        assert_eq!(wire.depth, 3);
        // SAFETY: scratch keeps all pointers in wire live until the
        // call returns.
        let decoded = unsafe { with_event(&wire, |event| event.to_owned()) };
        assert_eq!(decoded, Some(event.to_owned()));
    }

    cases!(round_trip;
        start_document(Event::StartDocument), end_document(Event::EndDocument),
        start_element(Event::StartElement(Name::new("urn:test", "item").with_prefix("p"))),
        end_element(Event::EndElement(Name::new("", "item"))),
        attribute(Event::Attribute(Name::new("", "count"), Value::Int(2))),
        characters(Event::Characters(Value::Str("é"))),
        namespace(Event::Namespace(NsDecl {prefix: "p", uri: "urn:test", local_element_ns: true})),
        comment(Event::Comment("example")),
        processing_instruction(Event::ProcessingInstruction {target: "p", data: "example"}),
        doctype(Event::Doctype(Doctype { name: "r", public_id: "", system_id: "r.dtd", text: "" })),
        entity(Event::EntityReference("external")),
        self_contained(Event::SelfContained),
    );

    #[test]
    fn lexical_event_keeps_the_original_text() {
        let mut scratch = Scratch::default();
        let wire = event_to(
            &mut scratch,
            &Event::Characters(Value::Str("+0042")),
            1,
            true,
        );
        assert_eq!(wire.value.flags, EXI_VF_LEXICAL);
        // SAFETY: scratch owns the encoded string.
        let event = unsafe { with_event(&wire, |event| event.to_owned()) };
        assert_eq!(
            event,
            Some(OwnedEvent::Characters(OwnedValue::Str("+0042".into())))
        );
    }

    #[test]
    fn namespace_requires_one_declaration() {
        let mut scratch = Scratch::default();
        let event = Event::Namespace(NsDecl {
            prefix: "",
            uri: "urn:test",
            local_element_ns: true,
        });
        let mut wire = event_to(&mut scratch, &event, 1, false);
        wire.ns_count = 0;
        // SAFETY: the original pointers are live and only the count
        // changed.
        assert!(unsafe { with_event(&wire, |_| ()) }.is_none());
        wire.ns_count = 1;
        wire.ns = core::ptr::null();
        // SAFETY: with_event checks for a missing declaration.
        assert!(unsafe { with_event(&wire, |_| ()) }.is_none());
    }
}
