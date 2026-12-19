// src/grammar/exig/read.rs
//
// Reading documents
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Reads a document from strict EXI.

use super::*;

/// An element of a decoded EXIG document.
#[derive(Default)]
pub(super) struct Node {
    pub(super) name: String,
    pub(super) attrs: Vec<(String, OwnedValue)>,
    pub(super) text: Option<OwnedValue>,
    pub(super) kids: Vec<Node>,
}

impl Node {
    pub(super) fn get(&self, k: &str) -> Option<&OwnedValue> {
        self.attrs.iter().find(|(n, _)| n == k).map(|(_, v)| v)
    }
    fn uint(&self, k: &str) -> Result<u32> {
        uint(self.get(k).ok_or_else(|| schema_err("an attribute missing"))?)
    }
    fn opt(&self, k: &str) -> Result<Option<u32>> {
        self.get(k).map(uint).transpose()
    }
    fn flag(&self, k: &str) -> bool {
        matches!(self.get(k), Some(OwnedValue::Bool(true)))
    }
    fn kid(&self, k: &str) -> Option<&Node> {
        self.kids.iter().find(|n| n.name == k)
    }
    pub(super) fn numbers(&self) -> Result<Vec<u32>> {
        match &self.text {
            None => Ok(Vec::new()),
            Some(OwnedValue::List(items)) => items.iter().map(uint).collect(),
            Some(_) => Err(schema_err("a list of numbers expected")),
        }
    }
}

/// Reads an EXIG document; [`Doc::to_model`] and [`Model::build`] check
/// it.
pub(super) fn read_doc(
    g: &GrammarSet,
    exig: &[u8],
    limits: Limits,
) -> Result<Doc> {
    let strings = GlobalStrings::new(GlobalConfig::new().chunk_bytes(1_024))?;
    let grammars = g.attach(&strings)?;
    let mut r: Reader<'_, 512> =
        Reader::new(ReaderConfig::new(&grammars).limits(limits))?;
    // The strict EXIG grammars hold the document to the EXIG schema, so
    // this only collects it into a tree.
    let mut stack: Vec<Node> = alloc::vec![Node::default()];
    let mut rest = exig;
    loop {
        rest = &rest[r.feed(rest)..];
        if rest.is_empty() {
            r.end_input();
        }
        match r.next()? {
            Step::Event(e, _) => match e.to_owned() {
                OwnedEvent::StartElement(n) => stack.push(Node {
                    name: n.as_name().local_name().to_string(),
                    ..Node::default()
                }),
                OwnedEvent::Attribute(n, v) => stack
                    .last_mut()
                    .expect("open")
                    .attrs
                    .push((n.as_name().local_name().to_string(), v)),
                OwnedEvent::Characters(v) => {
                    stack.last_mut().expect("open").text = Some(v)
                }
                OwnedEvent::EndElement(_) => {
                    let done = stack.pop().expect("open");
                    stack
                        .last_mut()
                        .ok_or_else(|| schema_err("unbalanced"))?
                        .kids
                        .push(done);
                }
                _ => {}
            },
            Step::NeedInput if rest.is_empty() => {
                return Err(Error::new(
                    ErrorKind::Truncated,
                    "the .exig ends early",
                ));
            }
            Step::NeedInput => {}
            Step::End => break,
        }
    }
    let opts = r.options().ok_or_else(|| {
        Error::new(ErrorKind::Header, "an .exig without options in its header")
    })?;
    if !opts.strict() {
        return Err(Error::new(
            ErrorKind::Header,
            "an .exig that is not strict",
        ));
    }
    let root = stack
        .pop()
        .and_then(|mut n| n.kids.pop())
        .ok_or_else(|| schema_err("an empty .exig"))?;
    doc_of(&root)
}

fn uint(v: &OwnedValue) -> Result<u32> {
    match v {
        OwnedValue::Int(i) => {
            u32::try_from(*i).map_err(|_| schema_err("a number out of range"))
        }
        _ => Err(schema_err("a number expected")),
    }
}

pub(super) fn text(v: &OwnedValue) -> Result<String> {
    match v {
        OwnedValue::Str(s) => Ok(s.to_string()),
        OwnedValue::Enum { text, .. } => Ok(text.to_string()),
        _ => Err(schema_err("text expected")),
    }
}

fn node_text(n: &Node) -> Result<String> {
    n.text.as_ref().map_or(Ok(String::new()), text)
}

fn doc_of(root: &Node) -> Result<Doc> {
    let mut d = Doc {
        builtin_types: root.flag("builtinTypes"),
        all_global: root.flag("allGlobal"),
        ..Doc::default()
    };
    for k in &root.kids {
        match k.name.as_str() {
            "strings" => {
                for u in &k.kids {
                    let uri = text(u.get("value").ok_or_else(|| {
                        schema_err("a URI without a value")
                    })?)?;
                    let locals =
                        u.kids.iter().map(node_text).collect::<Result<_>>()?;
                    d.strings.push((uri, locals));
                }
            }
            "simpleTypes" => {
                for s in &k.kids {
                    d.simple.push(simple_of(s)?);
                }
            }
            "elementSets" => {
                for s in &k.kids {
                    d.sets.push(s.numbers()?);
                }
            }
            "attributes" => {
                for a in &k.kids {
                    d.pool.push(AttrUse {
                        uri: a.uint("uri")?,
                        local: a.uint("local")?,
                        ty: a.uint("type")?,
                        required: a.flag("required"),
                    });
                }
            }
            "attributeSet" => d.shared = Some(k.numbers()?),
            "types" => {
                for t in &k.kids {
                    d.types.push(type_of(t)?);
                }
            }
            "elements" => {
                for e in &k.kids {
                    d.elements.push((
                        e.uint("uri")?,
                        e.uint("local")?,
                        e.uint("type")?,
                        e.flag("nillable"),
                    ));
                }
            }
            "global" => d.globals.push(uint(
                k.text
                    .as_ref()
                    .ok_or_else(|| schema_err("an empty global"))?,
            )?),
            _ => {}
        }
    }
    Ok(d)
}

fn simple_of(s: &Node) -> Result<Representation> {
    use DateTimeKind::*;
    let bad = || {
        schema_err("a simple type whose facets do not fit its representation")
    };
    let long = |k: &str| match s.get(k) {
        Some(OwnedValue::Int(i)) => Ok(*i),
        _ => Err(bad()),
    };
    Ok(match s.name.as_str() {
        "string" => Representation::String {
            charset: s
                .kid("charset")
                .map(|c| node_text(c).map(|t| t.chars().collect()))
                .transpose()?,
        },
        "boolean" => Representation::Boolean { pattern: false },
        "booleanPattern" => Representation::Boolean { pattern: true },
        "integer" => Representation::Integer(IntegerRep::Signed),
        "unsignedInteger" => Representation::Integer(IntegerRep::Unsigned),
        "boundedInteger" => Representation::Integer(IntegerRep::Bounded {
            min: long("minInclusive")?,
            max: long("maxInclusive")?,
        }),
        "decimal" => Representation::Decimal,
        "float" => Representation::Float,
        "hexBinary" => Representation::Binary(BinaryKind::Hex),
        "base64Binary" => Representation::Binary(BinaryKind::Base64),
        "gYear" => Representation::DateTime(GYear),
        "gYearMonth" => Representation::DateTime(GYearMonth),
        "date" => Representation::DateTime(Date),
        "dateTime" => Representation::DateTime(DateTime),
        "gMonth" => Representation::DateTime(GMonth),
        "gMonthDay" => Representation::DateTime(GMonthDay),
        "gDay" => Representation::DateTime(GDay),
        "time" => Representation::DateTime(Time),
        "list" => Representation::List(SimpleTypeId(s.uint("itemType")?)),
        "enumeration" => Representation::Enumeration {
            values: s
                .kids
                .iter()
                .map(|v| node_text(v).map(Box::from))
                .collect::<Result<Vec<Box<str>>>>()?
                .into(),
            base: SimpleTypeId(s.uint("base")?),
        },
        _ => return Err(bad()),
    })
}

pub(super) fn type_of(t: &Node) -> Result<DType> {
    let name = match (t.opt("uri")?, t.opt("local")?) {
        (Some(u), Some(l)) => Some((u, l)),
        (None, None) => None,
        _ => {
            return Err(schema_err(
                "a type name without its URI or local name",
            ));
        }
    };
    let mut d = DType {
        name,
        castable: t.flag("castable"),
        base: t.opt("base")?,
        attrs: None,
        wild: Vec::new(),
        content: DContent::Empty,
    };
    for k in &t.kids {
        match k.name.as_str() {
            "attributes" => {
                let set = k.opt("set")?;
                if set.is_some_and(|n| n != 0) {
                    return Err(schema_err(
                        "an attribute set other than zero",
                    ));
                }
                d.attrs = Some((set.is_some(), k.numbers()?));
            }
            "anyAttribute" => d.wild.push(k.opt("uri")?),
            "empty" => d.content = DContent::Empty,
            "scalar" => d.content = DContent::Scalar(k.uint("type")?),
            "content" => {
                let mut states = Vec::with_capacity(k.kids.len());
                for s in &k.kids {
                    let mut ps = Vec::with_capacity(s.kids.len());
                    for p in &s.kids {
                        let next = p.opt("next")?;
                        ps.push(match p.name.as_str() {
                            "se" => {
                                DProd::Se { element: p.uint("element")?, next }
                            }
                            "seSet" => {
                                DProd::SeSet { set: p.uint("set")?, next }
                            }
                            "seUri" => {
                                DProd::SeUri { uri: p.uint("uri")?, next }
                            }
                            "seAny" => DProd::SeAny { next },
                            "ee" => DProd::EE,
                            "ch" => DProd::Ch { ty: p.uint("type")?, next },
                            "at" => DProd::At {
                                uri: p.uint("uri")?,
                                local: p.uint("local")?,
                                ty: p.uint("type")?,
                                next,
                            },
                            "atUri" => {
                                DProd::AtUri { uri: p.uint("uri")?, next }
                            }
                            "atAny" => DProd::AtAny { next },
                            _ => {
                                return Err(schema_err(
                                    "an unknown production",
                                ));
                            }
                        });
                    }
                    states.push(ps);
                }
                d.content = DContent::States(states);
            }
            _ => {}
        }
    }
    Ok(d)
}
