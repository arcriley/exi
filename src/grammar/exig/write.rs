// src/grammar/exig/write.rs
//
// Writing documents
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Writes a document as strict EXI.

use super::*;

fn rep_name(r: &Representation) -> &'static str {
    use DateTimeKind::*;
    match r {
        Representation::String { .. } => "string",
        Representation::Boolean { pattern: false } => "boolean",
        Representation::Boolean { pattern: true } => "booleanPattern",
        Representation::Integer(IntegerRep::Signed) => "integer",
        Representation::Integer(IntegerRep::Unsigned) => "unsignedInteger",
        Representation::Integer(IntegerRep::Bounded { .. }) => {
            "boundedInteger"
        }
        Representation::Decimal => "decimal",
        Representation::Float => "float",
        Representation::Binary(BinaryKind::Hex) => "hexBinary",
        Representation::Binary(BinaryKind::Base64) => "base64Binary",
        Representation::DateTime(GYear) => "gYear",
        Representation::DateTime(GYearMonth) => "gYearMonth",
        Representation::DateTime(Date) => "date",
        Representation::DateTime(DateTime) => "dateTime",
        Representation::DateTime(GMonth) => "gMonth",
        Representation::DateTime(GMonthDay) => "gMonthDay",
        Representation::DateTime(GDay) => "gDay",
        Representation::DateTime(Time) => "time",
        Representation::List(_) => "list",
        Representation::Enumeration { .. } => "enumeration",
    }
}

pub(super) fn numbers(v: &[u32]) -> OwnedValue {
    OwnedValue::List(v.iter().map(|&x| OwnedValue::Int(x as i64)).collect())
}

/// Writes the EXIG document `d` with the EXIG grammars `g`.
pub(super) fn write_doc(g: &GrammarSet, d: &Doc) -> Result<Vec<u8>> {
    let strings = GlobalStrings::new(GlobalConfig::new().chunk_bytes(1_024))?;
    let grammars = g.attach(&strings)?;
    let cfg = WriterConfig::new(exig_options(), &grammars)
        .header(Header::WithOptions { cookie: false });
    let mut w = Writer::new(Vec::new(), cfg)?;
    type W<'a> = Writer<'a, Vec<u8>>;
    let el = |w: &mut W<'_>, local: &str| w.start_element((EXIG_NS, local));
    let int = |w: &mut W<'_>, name: &str, v: u32| {
        w.attribute(name, OwnedValue::Int(v as i64).as_value())
    };
    // An element with only numbers for attributes, without the ones
    // that are `None`.
    let ints = |w: &mut W<'_>, local: &str, attrs: &[(&str, Option<u32>)]| {
        el(w, local)?;
        for &(name, v) in attrs {
            if let Some(v) = v {
                int(w, name, v)?;
            }
        }
        w.end_element()
    };
    let leaf = |w: &mut W<'_>, local: &str, v: OwnedValue| -> Result<()> {
        w.start_element((EXIG_NS, local))?;
        w.text(v.as_value())?;
        w.end_element()
    };
    el(&mut w, "grammars")?;
    if d.all_global {
        w.attribute("allGlobal", true)?;
    }
    if d.builtin_types {
        w.attribute("builtinTypes", true)?;
    }
    el(&mut w, "strings")?;
    for (u, locals) in &d.strings {
        el(&mut w, "uri")?;
        w.attribute("value", u.as_str())?;
        for l in locals {
            leaf(&mut w, "local", OwnedValue::Str(l.as_str().into()))?;
        }
        w.end_element()?;
    }
    w.end_element()?;
    el(&mut w, "simpleTypes")?;
    for r in &d.simple {
        el(&mut w, rep_name(r))?;
        match r {
            Representation::Integer(IntegerRep::Bounded { min, max }) => {
                w.attribute("maxInclusive", OwnedValue::Int(*max).as_value())?;
                w.attribute("minInclusive", OwnedValue::Int(*min).as_value())?;
            }
            Representation::List(i) => int(&mut w, "itemType", i.0)?,
            Representation::Enumeration { base, values } => {
                int(&mut w, "base", base.0)?;
                for v in values.iter() {
                    leaf(&mut w, "value", OwnedValue::Str(v.clone()))?;
                }
            }
            Representation::String { charset: Some(cs) } => leaf(
                &mut w,
                "charset",
                OwnedValue::Str(cs.iter().collect::<String>().into()),
            )?,
            _ => {}
        }
        w.end_element()?;
    }
    w.end_element()?;
    el(&mut w, "elementSets")?;
    for s in &d.sets {
        leaf(&mut w, "set", numbers(s))?;
    }
    w.end_element()?;
    el(&mut w, "attributes")?;
    for a in &d.pool {
        el(&mut w, "attribute")?;
        int(&mut w, "local", a.local)?;
        if a.required {
            w.attribute("required", true)?;
        }
        int(&mut w, "type", a.ty)?;
        int(&mut w, "uri", a.uri)?;
        w.end_element()?;
    }
    w.end_element()?;
    if let Some(s) = &d.shared {
        leaf(&mut w, "attributeSet", numbers(s))?;
    }
    el(&mut w, "types")?;
    for t in &d.types {
        el(&mut w, "type")?;
        if let Some(b) = t.base {
            int(&mut w, "base", b)?;
        }
        if t.castable {
            w.attribute("castable", true)?;
        }
        if let Some((u, l)) = t.name {
            int(&mut w, "local", l)?;
            int(&mut w, "uri", u)?;
        }
        if let Some((with_set, own)) = &t.attrs {
            el(&mut w, "attributes")?;
            if *with_set {
                int(&mut w, "set", 0)?;
            }
            w.text(numbers(own).as_value())?;
            w.end_element()?;
        }
        for wc in &t.wild {
            ints(&mut w, "anyAttribute", &[("uri", *wc)])?;
        }
        match &t.content {
            DContent::Empty => ints(&mut w, "empty", &[])?,
            DContent::Scalar(ty) => {
                ints(&mut w, "scalar", &[("type", Some(*ty))])?
            }
            DContent::States(ss) => {
                el(&mut w, "content")?;
                for st in ss {
                    el(&mut w, "state")?;
                    for p in st {
                        match p {
                            DProd::Se { element, next } => ints(
                                &mut w,
                                "se",
                                &[
                                    ("element", Some(*element)),
                                    ("next", *next),
                                ],
                            )?,
                            DProd::SeSet { set, next } => ints(
                                &mut w,
                                "seSet",
                                &[("next", *next), ("set", Some(*set))],
                            )?,
                            DProd::SeUri { uri, next } => ints(
                                &mut w,
                                "seUri",
                                &[("next", *next), ("uri", Some(*uri))],
                            )?,
                            DProd::SeAny { next } => {
                                ints(&mut w, "seAny", &[("next", *next)])?
                            }
                            DProd::EE => ints(&mut w, "ee", &[])?,
                            DProd::Ch { ty, next } => ints(
                                &mut w,
                                "ch",
                                &[("next", *next), ("type", Some(*ty))],
                            )?,
                            DProd::At { uri, local, ty, next } => ints(
                                &mut w,
                                "at",
                                &[
                                    ("local", Some(*local)),
                                    ("next", *next),
                                    ("type", Some(*ty)),
                                    ("uri", Some(*uri)),
                                ],
                            )?,
                            DProd::AtUri { uri, next } => ints(
                                &mut w,
                                "atUri",
                                &[("next", *next), ("uri", Some(*uri))],
                            )?,
                            DProd::AtAny { next } => {
                                ints(&mut w, "atAny", &[("next", *next)])?
                            }
                        }
                    }
                    w.end_element()?;
                }
                w.end_element()?;
            }
        }
        w.end_element()?;
    }
    w.end_element()?;
    el(&mut w, "elements")?;
    for &(u, l, ty, nil) in &d.elements {
        el(&mut w, "element")?;
        int(&mut w, "local", l)?;
        if nil {
            w.attribute("nillable", true)?;
        }
        int(&mut w, "type", ty)?;
        int(&mut w, "uri", u)?;
        w.end_element()?;
    }
    w.end_element()?;
    for &gl in &d.globals {
        leaf(&mut w, "global", OwnedValue::Int(gl as i64))?;
    }
    w.end_element()?;
    w.end_document()?;
    Ok(w.into_sink())
}
