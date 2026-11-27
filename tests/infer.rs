// tests/infer.rs
//
// Schema inference tests
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Schemas learned from the documents in `fixtures/input/infer` accept those documents in
//! strict streams, and the streams read back to the same elements, attributes and text.
#![cfg(feature = "infer")]

use std::path::Path;

use exi::grammar::{GrammarSet, Grammars};
use exi::infer::{Fit, SchemaInference};
use exi::strings::{GlobalConfig, GlobalStrings};
use exi::xml::{XmlConfig, XmlReader};
use exi::{
    Coding, EventSink, Options, OwnedEvent, OwnedValue, Reader, ReaderConfig, Step, Writer,
    WriterConfig,
};

fn corpus(names: &[&str]) -> Vec<Vec<u8>> {
    names
        .iter()
        .map(|n| std::fs::read(Path::new("fixtures/input/infer").join(n)).unwrap())
        .collect()
}

/// XML text to strict EXI under `g`.
fn encode(g: &Grammars<'_>, xml: &[u8]) -> exi::Result<Vec<u8>> {
    let opts = Options::builder()
        .coding(Coding::ByteAligned)
        .strict(true)
        .build()?;
    let mut x: XmlReader =
        XmlReader::new(XmlConfig::new().report_comments(false).report_pis(false), g);
    let mut w = Writer::new(Vec::new(), WriterConfig::new(opts, g))?;
    let mut rest = xml;
    loop {
        rest = &rest[x.feed(rest)..];
        if rest.is_empty() {
            x.end_input();
        }
        if exi::transcode(&mut x, &mut w)? == exi::Status::End {
            return Ok(w.into_sink());
        }
    }
}

/// What a strict stream keeps of a document, to compare: element names, attribute names
/// and values as text, and text that is not whitespace.
fn essence(events: impl IntoIterator<Item = OwnedEvent>) -> Vec<String> {
    let mut out = Vec::new();
    let mut attrs: Vec<String> = Vec::new();
    let flush = |out: &mut Vec<String>, attrs: &mut Vec<String>| {
        attrs.sort();
        out.append(attrs);
    };
    for e in events {
        match e {
            OwnedEvent::StartElement(n) => {
                flush(&mut out, &mut attrs);
                out.push(format!(
                    "<{{{}}}{}",
                    n.as_name().uri(),
                    n.as_name().local_name()
                ));
            }
            OwnedEvent::Attribute(n, v) => attrs.push(format!(
                "@{{{}}}{}={}",
                n.as_name().uri(),
                n.as_name().local_name(),
                text(&v)
            )),
            OwnedEvent::Characters(v) => {
                let t = text(&v);
                if !t.trim().is_empty() {
                    flush(&mut out, &mut attrs);
                    out.push(t.trim().to_string());
                }
            }
            OwnedEvent::EndElement(_) => {
                flush(&mut out, &mut attrs);
                out.push(">".into());
            }
            _ => {}
        }
    }
    out
}

/// Values as text, numbers in a canonical form so "9.99" and Decimal(9.99) compare equal.
fn text(v: &OwnedValue) -> String {
    let mut buf = vec![0u8; 4096];
    let s = v.as_value().write_lexical(&mut buf).unwrap().to_string();
    match s.parse::<f64>() {
        Ok(f) if !s.contains(['-', ':']) || s.starts_with('-') && !s.contains(':') => {
            format!("{f}")
        }
        _ => s,
    }
}

fn xml_events(g: &Grammars<'_>, xml: &[u8]) -> Vec<OwnedEvent> {
    let mut x: XmlReader =
        XmlReader::new(XmlConfig::new().report_comments(false).report_pis(false), g);
    let mut out = Vec::new();
    let mut rest = xml;
    loop {
        rest = &rest[x.feed(rest)..];
        if rest.is_empty() {
            x.end_input();
        }
        loop {
            match x.next().unwrap() {
                Step::Event(e, _) => out.push(e.to_owned()),
                Step::NeedInput => break,
                Step::End => return out,
            }
        }
    }
}

fn exi_events(g: &Grammars<'_>, exi: &[u8]) -> Vec<OwnedEvent> {
    let mut r: Reader = Reader::new(ReaderConfig::new(g)).unwrap();
    r.feed(exi);
    r.end_input();
    let mut out = Vec::new();
    loop {
        match r.next().unwrap() {
            Step::Event(e, _) => out.push(e.to_owned()),
            Step::End => return out,
            Step::NeedInput => panic!("all input given"),
        }
    }
}

fn learn(fit: Fit, docs: &[Vec<u8>]) -> GrammarSet {
    let mut l = SchemaInference::new().fit(fit);
    for d in docs {
        l.document(d).unwrap();
    }
    match l.grammars() {
        Ok(g) => g,
        Err(e) => {
            for s in l.schemas() {
                eprintln!("--- {}\n{}", s.location, s.text);
            }
            panic!("{e}");
        }
    }
}

fn round_trip(names: &[&str]) {
    let docs = corpus(names);
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    for fit in [Fit::General, Fit::Exact] {
        let set = learn(fit, &docs);
        let g = set.attach(&strings).unwrap();
        for (n, d) in names.iter().zip(&docs) {
            let exi = encode(&g, d).unwrap_or_else(|e| panic!("{n} {fit:?}: {e}"));
            assert_eq!(
                essence(exi_events(&g, &exi)),
                essence(xml_events(&g, d)),
                "{n} {fit:?}"
            );
            eprintln!(
                "{n} {fit:?}: {} octets of XML, {} of EXI",
                d.len(),
                exi.len()
            );
        }
    }
}

#[test]
fn svg() {
    round_trip(&["logo.svg"]);
}

#[test]
fn atom() {
    round_trip(&["feed.xml"]);
}

#[test]
fn orders_in_two_orders() {
    round_trip(&["orders-1.xml", "orders-2.xml"]);
}

#[test]
fn every_document_at_once() {
    round_trip(&["logo.svg", "feed.xml", "orders-1.xml", "orders-2.xml"]);
}

/// The learned model: a choice where the examples disagree on order, a sequence where they
/// agree, and Exact's enumeration.
#[test]
fn orders_model() {
    let mut l = SchemaInference::new().fit(Fit::Exact);
    for d in corpus(&["orders-1.xml", "orders-2.xml"]) {
        l.document(&d).unwrap();
    }
    let t = &l.schemas()[0].text;
    assert!(t.contains("<xs:element name=\"order\">\n    <xs:complexType>\n      <xs:choice minOccurs=\"0\" maxOccurs=\"unbounded\">"), "{t}");
    assert!(t.contains("<xs:element name=\"orders\">\n    <xs:complexType>\n      <xs:sequence>\n        <xs:element ref=\"order\" maxOccurs=\"unbounded\"/>"), "{t}");
    assert!(
        t.contains("<xs:enumeration value=\"open\"/>\n      <xs:enumeration value=\"shipped\"/>"),
        "{t}"
    );
    assert!(
        t.contains("<xs:attribute name=\"paid\" type=\"xs:boolean\" use=\"required\"/>"),
        "{t}"
    );
    assert!(
        t.contains("<xs:element name=\"date\" type=\"xs:date\"/>"),
        "{t}"
    );
}

/// Writes the learned schemas to `fixtures/input/inferred/<kind>/` for EXIficient
/// (`fixtures/manifest.tsv`). Run with `--ignored` after changing inference.
#[test]
#[ignore]
fn write_inferred_fixtures() {
    for (kind, names) in [
        ("svg", &["logo.svg"][..]),
        ("atom", &["feed.xml"][..]),
        ("orders", &["orders-1.xml", "orders-2.xml"][..]),
    ] {
        for fit in [Fit::General, Fit::Exact] {
            let mut l = SchemaInference::new().fit(fit);
            for d in corpus(names) {
                l.document(&d).unwrap();
            }
            let dir = Path::new("fixtures/input/inferred").join(format!(
                "{kind}-{}",
                if fit == Fit::Exact {
                    "exact"
                } else {
                    "general"
                }
            ));
            std::fs::create_dir_all(&dir).unwrap();
            for s in l.schemas() {
                std::fs::write(dir.join(&s.location), &s.text).unwrap();
            }
        }
    }
}

#[test]
fn as_an_event_sink() {
    // Any event source feeds it: here the events of one document, given one by one.
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let set = GrammarSet::schemaless();
    let g = set.attach(&strings).unwrap();
    let mut l = SchemaInference::new();
    for e in xml_events(&g, b"<a><b>1</b><b>2</b></a>") {
        l.event(&e.as_event()).unwrap();
    }
    assert!(
        l.schemas()[0]
            .text
            .contains("<xs:element name=\"b\" type=\"xs:unsignedInt\"/>")
    );
}

/// The schema learned from `docs`, in General fit.
fn schema_of(docs: &[&str]) -> String {
    let mut l = SchemaInference::new();
    for d in docs {
        l.document(d.as_bytes()).unwrap();
    }
    l.schemas()[0].text.clone()
}

/// Each new document widens a value's type to one every value so far fits.
#[test]
fn types_widen_across_documents() {
    let count = |docs: &[&str]| {
        let t = schema_of(docs);
        let at = t.find("name=\"count\" type=\"").unwrap() + "name=\"count\" type=\"".len();
        t[at..at + t[at..].find('"').unwrap()].to_string()
    };
    let (five, minus, word) = ("<count>5</count>", "<count>-3</count>", "<count>hello</count>");
    assert_eq!(count(&[five]), "xs:unsignedInt");
    assert_eq!(count(&[five, minus]), "xs:int");
    assert_eq!(count(&[five, minus, word]), "xs:string");
    assert_eq!(count(&[minus, five]), count(&[five, minus])); // order does not matter
    assert_eq!(count(&["<count>1.5</count>", five]), "xs:decimal");
    assert_eq!(count(&["<count>true</count>", "<count>false</count>"]), "xs:boolean");
    assert_eq!(count(&["<count>true</count>", "<count>1</count>"]), "xs:string");
    assert_eq!(count(&["<count>2026-11-27</count>"]), "xs:date");
    assert_eq!(count(&["<count>2026-11-27</count>", "<count>2026-11-27T10:00:00</count>"]), "xs:string");
    assert_eq!(count(&["<count/>", five]), "xs:string"); // empty only fits string
}

#[test]
fn text_beside_children_is_mixed() {
    let t = schema_of(&["<p>text <b>bold</b> more</p>"]);
    assert!(t.contains("<xs:complexType mixed=\"true\">"), "{t}");
}

/// A schema learned with Exact accepts its examples, and refuses documents outside them.
#[test]
fn exact_schemas_refuse_what_was_not_seen() {
    let examples = [
        r#"<log><e level="info" code="200"/><e level="warn" code="404"/></log>"#,
        r#"<log><e level="info" code="301"/><e level="warn" code="200"/></log>"#,
    ];
    let mut l = SchemaInference::new().fit(Fit::Exact);
    for d in examples {
        l.document(d.as_bytes()).unwrap();
    }
    let set = l.grammars().unwrap();
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let g = set.attach(&strings).unwrap();
    for d in examples {
        encode(&g, d.as_bytes()).unwrap();
    }
    for refused in [
        r#"<log><e level="debug" code="200"/></log>"#, // a value outside the enumeration
        r#"<log><e level="info" code="999"/></log>"#,  // outside the learned range
        r#"<log><e code="200"/></log>"#,               // a required attribute missing
        r#"<log><e level="info" code="200" x="1"/></log>"#, // an attribute never seen
        r#"<log><f/></log>"#,                          // an element never seen
    ] {
        assert!(encode(&g, refused.as_bytes()).is_err(), "accepted: {refused}");
    }
}

#[test]
fn nothing_learned() {
    let l = SchemaInference::new();
    assert!(l.schemas().is_empty());
    assert_eq!(l.grammars().unwrap_err().kind(), exi::ErrorKind::State);
}

/// The same documents in the same order always give the same grammars. In another order a
/// choice lists its members as first seen, and the grammars follow schema order, so they
/// differ; both still accept every document.
#[test]
fn inference_is_deterministic() {
    let docs = corpus(&["orders-1.xml", "orders-2.xml"]);
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    for fit in [Fit::General, Fit::Exact] {
        let learn = |order: &[usize]| {
            let mut l = SchemaInference::new().fit(fit);
            for &i in order {
                l.document(&docs[i]).unwrap();
            }
            l.grammars().unwrap()
        };
        assert_eq!(learn(&[0, 1]).to_exig().unwrap(), learn(&[0, 1]).to_exig().unwrap());
        let reversed = learn(&[1, 0]);
        let g = reversed.attach(&strings).unwrap();
        for d in &docs {
            encode(&g, d).unwrap_or_else(|e| panic!("{fit:?}: {e}"));
        }
    }
}
