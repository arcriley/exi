// src/grammar/components.rs
//
// Schema components to grammars
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Schema components as EXI grammars (EXI §8.5.4): the XSD built-in
//! types, and the states of a type from its attributes and content
//! model. The XSD compiler reads components from XSD documents;
//! `dom::learn` learns them from example documents. Both build their
//! grammars here, so a learned schema and its XSD give the same
//! `.exig`.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

use crate::grammar::informed::{
    ElementId, GrammarBuilder, IntegerRep, Prod, Representation, SimpleTypeId,
    TypeId,
};
use crate::value::{BinaryKind, DateTimeKind};
use crate::{Error, ErrorKind, OwnedName, Result};

/// The XML Schema namespace.
pub(crate) const XS: &str = "http://www.w3.org/2001/XMLSchema";

/// The most states a content model may have, by default.
pub(crate) const MAX_STATES: usize = 65536;

/// Work allowed per state, in follow entries: positions added to
/// follow sets and positions read from them. A model with few states
/// can still have thousands of positions in each one.
const WORK_PER_STATE: usize = 64;

// =======================================================================================
// Built-in types
// =======================================================================================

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

pub(crate) const BUILTINS: &[Builtin] = &[
    ("anySimpleType", "anyType", Prim::String, None, None, None),
    ("string", "anySimpleType", Prim::String, None, None, None),
    ("boolean", "anySimpleType", Prim::Boolean, None, None, None),
    ("decimal", "anySimpleType", Prim::Decimal, None, None, None),
    ("float", "anySimpleType", Prim::Float, None, None, None),
    ("double", "anySimpleType", Prim::Float, None, None, None),
    ("duration", "anySimpleType", Prim::String, None, None, None),
    (
        "dateTime",
        "anySimpleType",
        Prim::DateTime(DateTimeKind::DateTime),
        None,
        None,
        None,
    ),
    (
        "time",
        "anySimpleType",
        Prim::DateTime(DateTimeKind::Time),
        None,
        None,
        None,
    ),
    (
        "date",
        "anySimpleType",
        Prim::DateTime(DateTimeKind::Date),
        None,
        None,
        None,
    ),
    (
        "gYearMonth",
        "anySimpleType",
        Prim::DateTime(DateTimeKind::GYearMonth),
        None,
        None,
        None,
    ),
    (
        "gYear",
        "anySimpleType",
        Prim::DateTime(DateTimeKind::GYear),
        None,
        None,
        None,
    ),
    (
        "gMonthDay",
        "anySimpleType",
        Prim::DateTime(DateTimeKind::GMonthDay),
        None,
        None,
        None,
    ),
    (
        "gDay",
        "anySimpleType",
        Prim::DateTime(DateTimeKind::GDay),
        None,
        None,
        None,
    ),
    (
        "gMonth",
        "anySimpleType",
        Prim::DateTime(DateTimeKind::GMonth),
        None,
        None,
        None,
    ),
    (
        "hexBinary",
        "anySimpleType",
        Prim::Binary(BinaryKind::Hex),
        None,
        None,
        None,
    ),
    (
        "base64Binary",
        "anySimpleType",
        Prim::Binary(BinaryKind::Base64),
        None,
        None,
        None,
    ),
    ("anyURI", "anySimpleType", Prim::String, None, None, None),
    ("QName", "anySimpleType", Prim::QName, None, None, None),
    ("NOTATION", "anySimpleType", Prim::QName, None, None, None),
    ("normalizedString", "string", Prim::String, None, None, None),
    ("token", "normalizedString", Prim::String, None, None, None),
    ("language", "token", Prim::String, None, None, None),
    ("Name", "token", Prim::String, None, None, None),
    ("NCName", "Name", Prim::String, None, None, None),
    ("ID", "NCName", Prim::String, None, None, None),
    ("IDREF", "NCName", Prim::String, None, None, None),
    ("ENTITY", "NCName", Prim::String, None, None, None),
    ("NMTOKEN", "token", Prim::String, None, None, None),
    ("IDREFS", "anySimpleType", Prim::None, None, None, Some("IDREF")),
    ("ENTITIES", "anySimpleType", Prim::None, None, None, Some("ENTITY")),
    ("NMTOKENS", "anySimpleType", Prim::None, None, None, Some("NMTOKEN")),
    ("integer", "decimal", Prim::Integer, None, None, None),
    ("nonPositiveInteger", "integer", Prim::Integer, None, Some(0), None),
    (
        "negativeInteger",
        "nonPositiveInteger",
        Prim::Integer,
        None,
        Some(-1),
        None,
    ),
    (
        "long",
        "integer",
        Prim::Integer,
        Some(i64::MIN as i128),
        Some(i64::MAX as i128),
        None,
    ),
    (
        "int",
        "long",
        Prim::Integer,
        Some(i32::MIN as i128),
        Some(i32::MAX as i128),
        None,
    ),
    (
        "short",
        "int",
        Prim::Integer,
        Some(i16::MIN as i128),
        Some(i16::MAX as i128),
        None,
    ),
    (
        "byte",
        "short",
        Prim::Integer,
        Some(i8::MIN as i128),
        Some(i8::MAX as i128),
        None,
    ),
    ("nonNegativeInteger", "integer", Prim::Integer, Some(0), None, None),
    (
        "unsignedLong",
        "nonNegativeInteger",
        Prim::Integer,
        Some(0),
        Some(u64::MAX as i128),
        None,
    ),
    (
        "unsignedInt",
        "unsignedLong",
        Prim::Integer,
        Some(0),
        Some(u32::MAX as i128),
        None,
    ),
    (
        "unsignedShort",
        "unsignedInt",
        Prim::Integer,
        Some(0),
        Some(u16::MAX as i128),
        None,
    ),
    (
        "unsignedByte",
        "unsignedShort",
        Prim::Integer,
        Some(0),
        Some(u8::MAX as i128),
        None,
    ),
    (
        "positiveInteger",
        "nonNegativeInteger",
        Prim::Integer,
        Some(1),
        None,
        None,
    ),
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

// =======================================================================================
// Components
// =======================================================================================

// The learner makes no wildcards or `xs:all`.
#[cfg_attr(not(feature = "xsd"), allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Wild {
    Any,
    /// URIs, sorted.
    List(Vec<String>),
}

#[derive(Clone, Debug)]
pub(crate) struct AttrUse {
    pub(crate) name: OwnedName,
    pub(crate) ty: SimpleTypeId,
    pub(crate) required: bool,
}

// The learner makes no wildcards or `xs:all`.
#[cfg_attr(not(feature = "xsd"), allow(dead_code))]
#[derive(Clone, Debug)]
pub(crate) enum Term {
    /// The element and the ones its substitution group adds, sorted by
    /// name.
    Elem(Vec<(ElementId, OwnedName)>),
    Any(Wild),
    Seq(Vec<Particle>),
    Choice(Vec<Particle>),
    All(Vec<Particle>),
}

#[derive(Clone, Debug)]
pub(crate) struct Particle {
    pub(crate) term: Term,
    pub(crate) min: u64,
    pub(crate) max: Option<u64>,
}

#[derive(Clone, Debug)]
pub(crate) enum Content {
    Empty,
    Simple(SimpleTypeId),
    Model(Particle),
}

/// A type's parts, before states are made.
#[derive(Clone, Debug)]
pub(crate) struct Parts {
    pub(crate) attrs: Vec<AttrUse>,
    pub(crate) wild: Option<Wild>,
    pub(crate) content: Content,
    pub(crate) mixed: bool,
}

// =======================================================================================
// States
// =======================================================================================

/// anyType (EXI §8.5.4.1.3.3): any attributes, then any content,
/// mixed.
pub(crate) fn ur_states(s: SimpleTypeId) -> Vec<Vec<Prod>> {
    alloc::vec![
        alloc::vec![
            Prod::AtAny { next: 0 },
            Prod::SeAny { next: 1 },
            Prod::EE,
            Prod::Ch { ty: s, next: 1 }
        ],
        alloc::vec![
            Prod::SeAny { next: 1 },
            Prod::EE,
            Prod::Ch { ty: s, next: 1 }
        ],
    ]
}

/// The states of a complex type: attribute states, then content
/// states.
pub(crate) fn assemble(
    p: &Parts,
    string: SimpleTypeId,
    max_states: usize,
) -> Result<Vec<Vec<Prod>>> {
    let content = match &p.content {
        Content::Empty if p.mixed => alloc::vec![alloc::vec![
            Prod::EE,
            Prod::Ch { ty: string, next: 0 }
        ]],
        Content::Empty => alloc::vec![alloc::vec![Prod::EE]],
        Content::Simple(st) => simple_states(*st),
        Content::Model(m) => content_states(m, p.mixed, string, max_states)?,
    };
    let mut attrs = p.attrs.clone();
    attrs.sort_by(|a, b| {
        (&*a.name.local, &*a.name.uri).cmp(&(&*b.name.local, &*b.name.uri))
    });
    let n = attrs.len() as u32;
    let wild: Vec<Prod> = match &p.wild {
        None => Vec::new(),
        Some(Wild::Any) => alloc::vec![Prod::AtAny { next: 0 }],
        Some(Wild::List(us)) => us
            .iter()
            .map(|u| Prod::AtUri { uri: u.as_str().into(), next: 0 })
            .collect(),
    };
    let with_wild = |state: u32| {
        wild.iter().map(|w| set_next(w, state)).collect::<Vec<_>>()
    };
    // The start tag's last state is a copy of the content's first,
    // with the wildcard; without a wildcard it is the content's
    // first state itself.
    let copy = !wild.is_empty();
    let off = n + copy as u32;
    let shift = |prods: &[Prod]| {
        prods.iter().map(|q| shift_next(q, off)).collect::<Vec<_>>()
    };
    let mut states: Vec<Vec<Prod>> =
        Vec::with_capacity(off as usize + content.len());
    // Built from the last attribute back to the first.
    let mut after: Vec<Prod> = shift(&content[0]);
    if copy {
        let mut s = after.clone();
        s.extend(with_wild(n));
        after = s.clone();
        states.push(s);
    }
    let mut rev: Vec<Vec<Prod>> = Vec::new();
    for i in (0..n).rev() {
        let a = &attrs[i as usize];
        // State i + 1 is the next attribute's, or, after the last,
        // the copy or the content's first state: both are number n.
        let next = i + 1;
        let mut s =
            alloc::vec![Prod::At { name: a.name.clone(), ty: a.ty, next }];
        s.extend(with_wild(i));
        if !a.required {
            s.extend(
                after
                    .iter()
                    .filter(|q| {
                        !matches!(q, Prod::AtAny { .. } | Prod::AtUri { .. })
                    })
                    .cloned(),
            );
        }
        sort_prods(&mut s);
        after = s.clone();
        rev.push(s);
    }
    rev.reverse();
    let mut out = rev;
    out.extend(states);
    for c in &content {
        out.push(shift(c));
    }
    for s in &mut out {
        sort_prods(s);
    }
    Ok(out)
}

/// The content states of a particle: a deterministic automaton over
/// its positions.
fn content_states(
    m: &Particle,
    mixed: bool,
    string: SimpleTypeId,
    max_states: usize,
) -> Result<Vec<Vec<Prod>>> {
    let ch = |s: &mut Vec<Prod>, me: u32| {
        if mixed {
            s.push(Prod::Ch { ty: string, next: me });
        }
    };
    // xs:all: one state that loops over its elements (EXI
    // §8.5.4.1.6).
    if let Term::All(items) = &m.term {
        let mut s = Vec::new();
        for it in items {
            collect_all_prods(&it.term, &mut s);
        }
        s.push(Prod::EE);
        ch(&mut s, 0);
        return Ok(alloc::vec![s]);
    }
    let mut g = Glushkov {
        budget: max_states.saturating_mul(WORK_PER_STATE),
        ..Glushkov::default()
    };
    let f = g.particle(m, max_states)?;
    // Each position's group keys: rank, then first appearance.
    let ranks: Vec<Vec<(u8, usize)>> = g
        .keys
        .iter()
        .map(|ks| ks.iter().map(|k| (k.rank(), g.order(k))).collect())
        .collect();
    // Subset construction from the start position.
    const START: usize = usize::MAX;
    let mut sets: Vec<Vec<usize>> = alloc::vec![alloc::vec![START]];
    let mut state_index: BTreeMap<Vec<usize>, usize> = BTreeMap::new();
    state_index.insert(alloc::vec![START], 0);
    let mut out: Vec<Vec<Prod>> = Vec::new();
    // The state that last saw each position, to skip repeats.
    let mut seen = alloc::vec![usize::MAX; g.keys.len()];
    let mut i = 0;
    while i < sets.len() {
        let set = sets[i].clone();
        let mut follows: Vec<usize> = Vec::new();
        for &p in &set {
            let n = if p == START { f.first.len() } else { g.follow[p].len() };
            g.spend(n)?;
            let from = if p == START { &f.first } else { &g.follow[p] };
            for &q in from {
                if seen[q] != i {
                    seen[q] = i;
                    follows.push(q);
                }
            }
        }
        // Group by what each position matches, ordered by rank
        // then first appearance.
        let mut groups: BTreeMap<(u8, usize), (TermKey, Vec<usize>)> =
            BTreeMap::new();
        for &q in &follows {
            for (k, gk) in g.keys[q].iter().zip(&ranks[q]) {
                groups
                    .entry(*gk)
                    .or_insert_with(|| (k.clone(), Vec::new()))
                    .1
                    .push(q);
            }
        }
        let mut s = Vec::new();
        for (_, (k, mut target)) in groups {
            target.sort();
            target.dedup();
            let next = match state_index.get(&target) {
                Some(&j) => j,
                None => {
                    if sets.len() >= max_states {
                        return Err(Error::new(
                            ErrorKind::Limit,
                            "a content model with more states than max_states",
                        ));
                    }
                    let j = sets.len();
                    state_index.insert(target.clone(), j);
                    sets.push(target);
                    j
                }
            } as u32;
            s.push(match k {
                TermKey::Elem(e, _) => Prod::Se { element: e, next },
                TermKey::Uri(u) => Prod::SeUri { uri: u.into(), next },
                TermKey::Any => Prod::SeAny { next },
            });
        }
        let accepts = set.iter().any(|p| {
            if *p == START { f.nullable } else { f.last.contains(p) }
        });
        if accepts {
            s.push(Prod::EE);
        }
        ch(&mut s, i as u32);
        out.push(s);
        i += 1;
    }
    Ok(out)
}

fn collect_all_prods(term: &Term, out: &mut Vec<Prod>) {
    match term {
        Term::Elem(es) => {
            for (e, _) in es {
                out.push(Prod::Se { element: *e, next: 0 });
            }
        }
        Term::Any(Wild::Any) => out.push(Prod::SeAny { next: 0 }),
        Term::Any(Wild::List(us)) => {
            for u in us {
                out.push(Prod::SeUri { uri: u.as_str().into(), next: 0 });
            }
        }
        Term::Seq(items) | Term::Choice(items) | Term::All(items) => {
            for it in items {
                collect_all_prods(&it.term, out);
            }
        }
    }
}

/// What a position matches. Elements compare by name: two declarations
/// of one name in one content model are one terminal.
#[derive(Clone, Debug)]
enum TermKey {
    Elem(ElementId, OwnedName),
    Uri(String),
    Any,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum OrderKey {
    Elem(Box<str>, Box<str>),
    Uri(String),
    Any,
}

impl TermKey {
    fn order_key(&self) -> OrderKey {
        match self {
            TermKey::Elem(_, n) => {
                OrderKey::Elem(n.uri.clone(), n.local.clone())
            }
            TermKey::Uri(u) => OrderKey::Uri(u.clone()),
            TermKey::Any => OrderKey::Any,
        }
    }
    fn rank(&self) -> u8 {
        match self {
            TermKey::Elem(..) => 0,
            TermKey::Uri(_) => 1,
            TermKey::Any => 2,
        }
    }
}

/// Positions of a content model (Glushkov's construction): each element
/// or wildcard occurrence, after occurrences are unrolled, is one
/// position.
#[derive(Default)]
struct Glushkov {
    keys: Vec<Vec<TermKey>>,
    follow: Vec<BTreeSet<usize>>,
    /// Terminals mapped to order of first appearance: schema order for
    /// SE productions.
    seen: BTreeMap<OrderKey, usize>,
    /// Follow entries added and read so far, and the most allowed.
    work: usize,
    budget: usize,
}

struct Frag {
    nullable: bool,
    first: BTreeSet<usize>,
    last: BTreeSet<usize>,
}

/// `a ∪ b`, adding the smaller set to the larger.
fn union(a: BTreeSet<usize>, b: BTreeSet<usize>) -> BTreeSet<usize> {
    let (mut big, small) = if a.len() < b.len() { (b, a) } else { (a, b) };
    big.extend(small);
    big
}

impl Glushkov {
    fn order(&self, k: &TermKey) -> usize {
        self.seen.get(&k.order_key()).copied().unwrap_or(usize::MAX)
    }

    fn empty() -> Frag {
        Frag { nullable: true, first: BTreeSet::new(), last: BTreeSet::new() }
    }

    /// `ErrorKind::Limit` once the work passes the budget.
    fn spend(&mut self, n: usize) -> Result<()> {
        self.work = self.work.saturating_add(n);
        if self.work > self.budget {
            return Err(Error::new(
                ErrorKind::Limit,
                "a content model too large for max_states",
            ));
        }
        Ok(())
    }

    fn seq(&mut self, a: Frag, b: Frag) -> Result<Frag> {
        self.spend(a.last.len().saturating_mul(b.first.len()))?;
        for &l in &a.last {
            self.follow[l].extend(b.first.iter().copied());
        }
        let first = if a.nullable { union(a.first, b.first) } else { a.first };
        let last = if b.nullable { union(a.last, b.last) } else { b.last };
        Ok(Frag { nullable: a.nullable && b.nullable, first, last })
    }

    /// `ErrorKind::Limit` once the positions pass `cap`.
    fn room(&self, cap: usize) -> Result<()> {
        if self.keys.len() > cap {
            return Err(Error::new(
                ErrorKind::Limit,
                "a content model with more states than max_states",
            ));
        }
        Ok(())
    }

    fn particle(&mut self, p: &Particle, cap: usize) -> Result<Frag> {
        self.room(cap)?;
        let mut out = Self::empty();
        for _ in 0..p.min {
            let t = self.term(&p.term, cap)?;
            out = self.seq(out, t)?;
            self.room(cap)?;
        }
        match p.max {
            None => {
                let t = self.term(&p.term, cap)?;
                self.spend(t.last.len().saturating_mul(t.first.len()))?;
                for &l in &t.last {
                    let f: Vec<usize> = t.first.iter().copied().collect();
                    self.follow[l].extend(f);
                }
                let star =
                    Frag { nullable: true, first: t.first, last: t.last };
                out = self.seq(out, star)?;
            }
            Some(max) => {
                // Up to max − min more copies, nested: (t (t (t)?)?)?.
                // The same language as t? t? t?, where each copy would
                // follow every later one, but each copy is followed
                // only by the next, so the work grows with the copies
                // and not their cube.
                let mut copies = Vec::new();
                for _ in p.min..max {
                    copies.push(self.term(&p.term, cap)?);
                    self.room(cap)?;
                }
                let mut rest = Self::empty();
                for t in copies.into_iter().rev() {
                    rest = Frag { nullable: true, ..self.seq(t, rest)? };
                }
                out = self.seq(out, rest)?;
            }
        }
        Ok(out)
    }

    fn term(&mut self, t: &Term, cap: usize) -> Result<Frag> {
        match t {
            Term::Elem(es) => {
                let keys: Vec<TermKey> = es
                    .iter()
                    .map(|(e, n)| TermKey::Elem(*e, n.clone()))
                    .collect();
                Ok(self.position(keys))
            }
            Term::Any(Wild::Any) => {
                Ok(self.position(alloc::vec![TermKey::Any]))
            }
            Term::Any(Wild::List(us)) => Ok(self.position(
                us.iter().map(|u| TermKey::Uri(u.clone())).collect(),
            )),
            Term::Seq(items) => {
                let mut out = Self::empty();
                for it in items {
                    let f = self.particle(it, cap)?;
                    out = self.seq(out, f)?;
                }
                Ok(out)
            }
            Term::Choice(items) | Term::All(items) => {
                let mut out = Frag {
                    nullable: items.is_empty(),
                    first: BTreeSet::new(),
                    last: BTreeSet::new(),
                };
                for it in items {
                    let f = self.particle(it, cap)?;
                    out.nullable |= f.nullable;
                    out.first.extend(f.first);
                    out.last.extend(f.last);
                }
                Ok(out)
            }
        }
    }

    fn position(&mut self, keys: Vec<TermKey>) -> Frag {
        let p = self.keys.len();
        for k in &keys {
            let next = self.seen.len();
            self.seen.entry(k.order_key()).or_insert(next);
        }
        self.keys.push(keys);
        self.follow.push(BTreeSet::new());
        Frag { nullable: false, first: [p].into(), last: [p].into() }
    }
}

pub(crate) fn simple_states(st: SimpleTypeId) -> Vec<Vec<Prod>> {
    alloc::vec![
        alloc::vec![Prod::Ch { ty: st, next: 1 }],
        alloc::vec![Prod::EE]
    ]
}

fn set_next(p: &Prod, n: u32) -> Prod {
    match p {
        Prod::AtAny { .. } => Prod::AtAny { next: n },
        Prod::AtUri { uri, .. } => Prod::AtUri { uri: uri.clone(), next: n },
        other => other.clone(),
    }
}

fn shift_next(p: &Prod, by: u32) -> Prod {
    let mut q = p.clone();
    match &mut q {
        Prod::At { next, .. }
        | Prod::AtUri { next, .. }
        | Prod::AtAny { next }
        | Prod::Se { next, .. }
        | Prod::SeUri { next, .. }
        | Prod::SeAny { next }
        | Prod::Ch { next, .. } => *next += by,
        Prod::EE => {}
    }
    q
}

/// Orders a state's productions as EXI assigns event codes: attributes
/// by local name then URI, then AT(uri:*) by URI, AT(*), the SE
/// productions in the order given (schema order), SE(uri:*), SE(*), EE,
/// CH. The sort is stable, so SE order is kept.
pub(crate) fn sort_prods(s: &mut Vec<Prod>) {
    fn rank(p: &Prod) -> u8 {
        match p {
            Prod::At { .. } => 1,
            Prod::AtUri { .. } => 2,
            Prod::AtAny { .. } => 3,
            Prod::Se { .. } => 4,
            Prod::SeUri { .. } => 5,
            Prod::SeAny { .. } => 6,
            Prod::EE => 7,
            Prod::Ch { .. } => 8,
        }
    }
    s.sort_by(|a, b| {
        rank(a).cmp(&rank(b)).then_with(|| match (a, b) {
            (Prod::At { name: x, .. }, Prod::At { name: y, .. }) => {
                (&*x.local, &*x.uri).cmp(&(&*y.local, &*y.uri))
            }
            (Prod::AtUri { uri: x, .. }, Prod::AtUri { uri: y, .. }) => {
                x.cmp(y)
            }
            _ => core::cmp::Ordering::Equal,
        })
    });
    s.dedup_by(|a, b| match (&*a, &*b) {
        (Prod::AtAny { .. }, Prod::AtAny { .. }) | (Prod::EE, Prod::EE) => {
            true
        }
        (Prod::At { name: x, .. }, Prod::At { name: y, .. }) => x == y,
        (Prod::AtUri { uri: x, .. }, Prod::AtUri { uri: y, .. }) => x == y,
        _ => false,
    });
}
