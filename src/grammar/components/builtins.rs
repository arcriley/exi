// src/grammar/components/builtins.rs
//
// XML Schema built-in types
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! The built-in simple types and their representations.

use super::*;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Prim {
    String,
    Boolean,
    Decimal,
    Integer,
    Float,
    Binary(BinaryKind),
    DateTime(DateTimeKind),
    /// QName and NOTATION: strings that are never enumerations.
    QName,
    /// Lists and unions have no primitive.
    None,
}

/// Name, base, primitive, integer bounds, list item.
pub(crate) type Builtin = (
    &'static str,
    &'static str,
    Prim,
    Option<i128>,
    Option<i128>,
    Option<&'static str>,
);

const fn plain(name: &'static str, base: &'static str, prim: Prim) -> Builtin {
    (name, base, prim, None, None, None)
}

const fn integer(
    name: &'static str,
    base: &'static str,
    min: Option<i128>,
    max: Option<i128>,
) -> Builtin {
    (name, base, Prim::Integer, min, max, None)
}

const fn list(name: &'static str, item: &'static str) -> Builtin {
    (name, "anySimpleType", Prim::None, None, None, Some(item))
}

#[rustfmt::skip] // one type on each line
pub(crate) const BUILTINS: &[Builtin] = &[
    plain("anySimpleType", "anyType", Prim::String),
    plain("string", "anySimpleType", Prim::String),
    plain("boolean", "anySimpleType", Prim::Boolean),
    plain("decimal", "anySimpleType", Prim::Decimal),
    plain("float", "anySimpleType", Prim::Float),
    plain("double", "anySimpleType", Prim::Float),
    plain("duration", "anySimpleType", Prim::String),
    plain("dateTime", "anySimpleType", Prim::DateTime(DateTimeKind::DateTime)),
    plain("time", "anySimpleType", Prim::DateTime(DateTimeKind::Time)),
    plain("date", "anySimpleType", Prim::DateTime(DateTimeKind::Date)),
    plain("gYearMonth", "anySimpleType", Prim::DateTime(DateTimeKind::GYearMonth)),
    plain("gYear", "anySimpleType", Prim::DateTime(DateTimeKind::GYear)),
    plain("gMonthDay", "anySimpleType", Prim::DateTime(DateTimeKind::GMonthDay)),
    plain("gDay", "anySimpleType", Prim::DateTime(DateTimeKind::GDay)),
    plain("gMonth", "anySimpleType", Prim::DateTime(DateTimeKind::GMonth)),
    plain("hexBinary", "anySimpleType", Prim::Binary(BinaryKind::Hex)),
    plain("base64Binary", "anySimpleType", Prim::Binary(BinaryKind::Base64)),
    plain("anyURI", "anySimpleType", Prim::String),
    plain("QName", "anySimpleType", Prim::QName),
    plain("NOTATION", "anySimpleType", Prim::QName),
    plain("normalizedString", "string", Prim::String),
    plain("token", "normalizedString", Prim::String),
    plain("language", "token", Prim::String),
    plain("Name", "token", Prim::String),
    plain("NCName", "Name", Prim::String),
    plain("ID", "NCName", Prim::String),
    plain("IDREF", "NCName", Prim::String),
    plain("ENTITY", "NCName", Prim::String),
    plain("NMTOKEN", "token", Prim::String),
    list("IDREFS", "IDREF"),
    list("ENTITIES", "ENTITY"),
    list("NMTOKENS", "NMTOKEN"),
    integer("integer", "decimal", None, None),
    integer("nonPositiveInteger", "integer", None, Some(0)),
    integer("negativeInteger", "nonPositiveInteger", None, Some(-1)),
    integer("long", "integer", Some(i64::MIN as i128), Some(i64::MAX as i128)),
    integer("int", "long", Some(i32::MIN as i128), Some(i32::MAX as i128)),
    integer("short", "int", Some(i16::MIN as i128), Some(i16::MAX as i128)),
    integer("byte", "short", Some(i8::MIN as i128), Some(i8::MAX as i128)),
    integer("nonNegativeInteger", "integer", Some(0), None),
    integer("unsignedLong", "nonNegativeInteger", Some(0), Some(u64::MAX as i128)),
    integer("unsignedInt", "unsignedLong", Some(0), Some(u32::MAX as i128)),
    integer("unsignedShort", "unsignedInt", Some(0), Some(u16::MAX as i128)),
    integer("unsignedByte", "unsignedShort", Some(0), Some(u8::MAX as i128)),
    integer("positiveInteger", "nonNegativeInteger", Some(1), None),
];

/// What a simple type is, beyond its representation: what derived types
/// need.
#[derive(Clone, Debug)]
pub(crate) struct SInfo {
    pub(crate) prim: Prim,
    pub(crate) union: bool,
    pub(crate) min: Option<i128>,
    pub(crate) max: Option<i128>,
    /// The patterns of the nearest type with patterns of its own,
    /// OR-ed.
    pub(crate) patterns: Option<Vec<String>>,
    /// For an enumeration: the type its values are of.
    pub(crate) enum_base: Option<SimpleTypeId>,
    pub(crate) rep: Representation,
}

pub(crate) fn plain_string() -> SInfo {
    SInfo {
        prim: Prim::String,
        union: false,
        min: None,
        max: None,
        patterns: None,
        enum_base: None,
        rep: Representation::String { charset: None },
    }
}

/// The representation of an atomic or union type from its facts
/// (table in the XSD compiler's module documentation). Lists are made
/// where their item is known. Strings get no restricted character set
/// here: that needs the patterns read, which the XSD compiler does.
pub(crate) fn rep_for(info: &SInfo) -> Representation {
    if let Representation::List(item) = info.rep {
        return Representation::List(item);
    }
    if info.union {
        return Representation::String { charset: None };
    }
    match info.prim {
        Prim::Boolean => {
            Representation::Boolean { pattern: info.patterns.is_some() }
        }
        Prim::Decimal => Representation::Decimal,
        Prim::Float => Representation::Float,
        Prim::Binary(k) => Representation::Binary(k),
        Prim::DateTime(k) => Representation::DateTime(k),
        Prim::Integer => match (info.min, info.max) {
            (Some(lo), Some(hi))
                if hi >= lo
                    && hi - lo < 4096
                    && lo >= i64::MIN as i128
                    && hi <= i64::MAX as i128 =>
            {
                Representation::Integer(IntegerRep::Bounded {
                    min: lo as i64,
                    max: hi as i64,
                })
            }
            (Some(lo), _) if lo >= 0 => {
                Representation::Integer(IntegerRep::Unsigned)
            }
            _ => Representation::Integer(IntegerRep::Signed),
        },
        Prim::String | Prim::QName | Prim::None => {
            Representation::String { charset: None }
        }
    }
}

/// The built-in types in a builder: a simple type and a type grammar
/// each, derived as XSD derives them, and anyType.
pub(crate) struct Builtins {
    /// The unnamed string type of untyped values.
    pub(crate) string: SimpleTypeId,
    pub(crate) any_type: TypeId,
    /// Indexed like the builder's simple types.
    pub(crate) info: Vec<SInfo>,
    /// By local name.
    pub(crate) simple: BTreeMap<&'static str, SimpleTypeId>,
    /// By local name, anyType included.
    pub(crate) types: BTreeMap<&'static str, TypeId>,
}

impl Builtins {
    /// Adds the built-in types to an empty builder.
    pub(crate) fn new(b: &mut GrammarBuilder) -> Builtins {
        let string =
            b.simple_type(None, Representation::String { charset: None });
        let mut out = Builtins {
            string,
            any_type: b.reserve_type(Some(OwnedName::new(XS, "anyType"))),
            info: alloc::vec![plain_string()],
            simple: BTreeMap::new(),
            types: BTreeMap::new(),
        };
        b.set_states(out.any_type, ur_states(string));
        out.types.insert("anyType", out.any_type);
        for &(name, ..) in BUILTINS {
            out.simple_type(b, name);
        }
        for &(name, ..) in BUILTINS {
            let t = b.reserve_type(Some(OwnedName::new(XS, name)));
            b.set_states(t, simple_states(out.simple[name]));
            out.types.insert(name, t);
        }
        for &(name, base, ..) in BUILTINS {
            b.derives(out.types[name], out.types[base]);
        }
        out
    }

    /// The simple type of a built-in, made with its list item first.
    fn simple_type(
        &mut self,
        b: &mut GrammarBuilder,
        local: &'static str,
    ) -> SimpleTypeId {
        if let Some(&t) = self.simple.get(local) {
            return t;
        }
        let &(name, _, prim, min, max, list) =
            BUILTINS.iter().find(|x| x.0 == local).expect("a built-in");
        let mut info = SInfo { prim, min, max, ..plain_string() };
        info.rep = match list {
            Some(item) => Representation::List(self.simple_type(b, item)),
            None => rep_for(&info),
        };
        let t =
            b.simple_type(Some(OwnedName::new(XS, name)), info.rep.clone());
        self.info.push(info);
        self.simple.insert(name, t);
        t
    }
}
