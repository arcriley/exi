// src/grammar/exig/doc.rs
//
// The document form
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! What an `.exig` document says, with names and types as numbers.

use super::*;

/// The EXIG elements of representations without facets.
#[rustfmt::skip]
pub(super) static PLAIN: [(&str, Representation); 16] = {
    use DateTimeKind::*;
    use Representation as R;
    [
        ("boolean", R::Boolean { pattern: false }),
        ("booleanPattern", R::Boolean { pattern: true }),
        ("integer", R::Integer(IntegerRep::Signed)),
        ("unsignedInteger", R::Integer(IntegerRep::Unsigned)),
        ("decimal", R::Decimal),
        ("float", R::Float),
        ("hexBinary", R::Binary(BinaryKind::Hex)),
        ("base64Binary", R::Binary(BinaryKind::Base64)),
        ("gYear", R::DateTime(GYear)),
        ("gYearMonth", R::DateTime(GYearMonth)),
        ("date", R::DateTime(Date)),
        ("dateTime", R::DateTime(DateTime)),
        ("gMonth", R::DateTime(GMonth)),
        ("gMonthDay", R::DateTime(GMonthDay)),
        ("gDay", R::DateTime(GDay)),
        ("time", R::DateTime(Time)),
    ]
};

/// An attribute use in the pool: name numbers, simple type, required.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct AttrUse {
    pub(super) uri: u32,
    pub(super) local: u32,
    pub(super) ty: u32,
    pub(super) required: bool,
}

/// A production of a content state as written. `next: None` is the
/// state it is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum DProd {
    Se { element: u32, next: Option<u32> },
    SeSet { set: u32, next: Option<u32> },
    SeUri { uri: u32, next: Option<u32> },
    SeAny { next: Option<u32> },
    EE,
    Ch { ty: u32, next: Option<u32> },
    At { uri: u32, local: u32, ty: u32, next: Option<u32> },
    AtUri { uri: u32, next: Option<u32> },
    AtAny { next: Option<u32> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum DContent {
    Empty,
    Scalar(u32),
    States(Vec<Vec<DProd>>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DType {
    pub(super) name: Option<(u32, u32)>,
    pub(super) castable: bool,
    pub(super) base: Option<u32>,
    /// Whether the shared attribute set is added, and the type's own
    /// pool numbers; `None` without attribute uses.
    pub(super) attrs: Option<(bool, Vec<u32>)>,
    /// Attribute wildcards: `None` is AT(*), `Some(uri)` AT(uri:*).
    pub(super) wild: Vec<Option<u32>>,
    pub(super) content: DContent,
}

/// An EXIG document as written.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(super) struct Doc {
    pub(super) builtin_types: bool,
    pub(super) all_global: bool,
    pub(super) strings: Vec<(String, Vec<String>)>,
    pub(super) simple: Vec<Representation>,
    pub(super) sets: Vec<Vec<u32>>,
    pub(super) pool: Vec<AttrUse>,
    pub(super) shared: Option<Vec<u32>>,
    pub(super) types: Vec<DType>,
    pub(super) elements: Vec<(u32, u32, u32, bool)>,
    pub(super) globals: Vec<u32>,
}

/// The initial string table of a grammar set: names as numbers.
pub(super) struct Names {
    pub(super) uris: Vec<String>,
    pub(super) locals: Vec<Vec<String>>,
}

impl Names {
    pub(super) fn new(strings: &[(String, Vec<String>)]) -> Result<Names> {
        let mut b = InitialEntries::schema();
        for (u, ls) in strings {
            b = b.uri(u);
            for l in ls {
                b = b.local(u, l);
            }
        }
        let e = b.build()?;
        let uris: Vec<String> =
            e.uris().iter().map(|u| u.to_string()).collect();
        let locals = (0..uris.len() as u32)
            .map(|u| e.locals(u).iter().map(|l| l.to_string()).collect())
            .collect();
        Ok(Names { uris, locals })
    }

    pub(super) fn uri(&self, u: &str) -> Result<u32> {
        self.uris
            .iter()
            .position(|x| x == u)
            .map(|i| i as u32)
            .ok_or_else(|| schema_err("a URI not in the string table"))
    }

    pub(super) fn name(&self, n: &OwnedName) -> Result<(u32, u32)> {
        let u = self.uri(&n.uri)?;
        let l = self.locals[u as usize]
            .iter()
            .position(|x| **x == *n.local)
            .ok_or_else(|| schema_err("a name not in the string table"))?;
        Ok((u, l as u32))
    }

    pub(super) fn uri_str(&self, u: u32) -> Result<&str> {
        self.uris
            .get(u as usize)
            .map(String::as_str)
            .ok_or_else(|| schema_err("a URI number out of range"))
    }

    pub(super) fn get(&self, u: u32, l: u32) -> Result<OwnedName> {
        let local = self
            .locals
            .get(u as usize)
            .and_then(|ls| ls.get(l as usize))
            .ok_or_else(|| schema_err("a name number out of range"))?;
        Ok(OwnedName::new(&self.uris[u as usize], local))
    }

    /// The sort key of the attribute pool: local name, then URI.
    pub(super) fn key(&self, u: u32, l: u32) -> (&str, &str) {
        (&self.locals[u as usize][l as usize], &self.uris[u as usize])
    }
}

/// The built-in types: the reference table every `builtinTypes`
/// document shares, taken from the EXIG schema's own grammars.
pub(super) struct Builtins {
    pub(super) simple: Vec<Representation>,
    /// The types without casts.
    pub(super) types: Vec<TypeModel>,
    /// Their casts among themselves.
    pub(super) casts: Vec<Vec<u32>>,
    pub(super) base: Vec<Option<u32>>,
}

pub(super) fn builtins() -> Result<Builtins> {
    let m = crate::grammar::exig_tables::model();
    let n = m
        .types
        .iter()
        .take_while(|t| t.name.as_ref().is_some_and(|x| &*x.uri == XS))
        .count();
    let mut k = 0usize;
    for t in &m.types[..n] {
        for p in t.states.iter().flatten() {
            if let Prod::At { ty, .. } | Prod::Ch { ty, .. } = p {
                k = k.max(ty.0 as usize + 1);
            }
        }
    }
    let casts: Vec<Vec<u32>> = m.types[..n]
        .iter()
        .map(|t| {
            t.casts.iter().copied().filter(|&c| (c as usize) < n).collect()
        })
        .collect();
    let base = bases(&casts, &m.types[..n])?;
    let types = m.types[..n]
        .iter()
        .map(|t| TypeModel { casts: Vec::new(), ..t.clone() })
        .collect();
    Ok(Builtins { simple: m.simple[..k].to_vec(), types, casts, base })
}

/// Each named type's base: of the types that may be cast to it, the one
/// with the fewest casts. Fails unless the casts are exactly the
/// descendants under these bases.
pub(super) fn bases(
    casts: &[Vec<u32>],
    types: &[TypeModel],
) -> Result<Vec<Option<u32>>> {
    let n = casts.len();
    let mut base = alloc::vec![None; n];
    for (i, b) in base.iter_mut().enumerate() {
        if types[i].name.is_none() {
            continue;
        }
        *b = (0..n)
            .filter(|&a| casts[a].contains(&(i as u32)))
            .min_by_key(|&a| (casts[a].len(), a))
            .map(|a| a as u32);
    }
    if descendants(&base)? != casts {
        return Err(Error::new(
            ErrorKind::Arg,
            "xsi:type casts that do not follow one base per type have no .exig form",
        ));
    }
    Ok(base)
}

/// The descendants of every type under `base`, ascending.
pub(super) fn descendants(base: &[Option<u32>]) -> Result<Vec<Vec<u32>>> {
    let n = base.len();
    let mut out = alloc::vec![Vec::new(); n];
    for i in 0..n {
        // Up the chain from i; a chain longer than n is a cycle.
        let mut a = base[i];
        let mut steps = 0;
        while let Some(b) = a {
            let b = b as usize;
            if b >= n || steps > n {
                return Err(schema_err(
                    "a base that does not exist or a cycle of bases",
                ));
            }
            out[b].push(i as u32);
            a = base[b];
            steps += 1;
        }
    }
    for d in &mut out {
        d.sort_unstable();
    }
    Ok(out)
}

/// Every element declaration, by local name then URI: the order of
/// global elements.
pub(super) fn global_order(elements: &[(OwnedName, u32, bool)]) -> Vec<u32> {
    let mut order: Vec<u32> = (0..elements.len() as u32).collect();
    order.sort_by_key(|&e| local_first(&elements[e as usize].0));
    order
}
