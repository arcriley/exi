// tests/roundtrip.rs
//
// XML and EXI round-trip tests
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Round trips through the whole pipeline: XML text → EXI → XML text, and EXI written and
//! read back with each option that changes the grammars.
#![cfg(feature = "xml")]

use exi::grammar::GrammarSet;
use exi::grammar::informed::{IntegerRep, Prod, Representation};
use exi::strings::{GlobalConfig, GlobalStrings};
use exi::xml::{PrefixPolicy, XmlConfig, XmlReader, XmlWriter, XmlWriterConfig};
use exi::{
    Coding, EventSink, Header, Options, OwnedEvent, OwnedName, OwnedValue, Preserve, Reader,
    ReaderConfig, Status, Step, Writer, WriterConfig, transcode,
};

/// XML text to EXI with `opts`, then back to XML text, reading both the XML and the EXI
/// `chunk` octets at a time. Small chunks split names, references and multi-byte
/// characters.
fn xml_exi_xml(xml: &str, opts: Options, policy: PrefixPolicy, chunk: usize) -> (Vec<u8>, String) {
    xml_exi_xml_with(&GrammarSet::schemaless(), xml, opts, policy, chunk)
}

fn xml_exi_xml_with(
    set: &GrammarSet,
    xml: &str,
    opts: Options,
    policy: PrefixPolicy,
    chunk: usize,
) -> (Vec<u8>, String) {
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let grammars = set.attach(&strings).unwrap();
    let cfg = XmlConfig::new().report_doctype(true);
    let mut x: XmlReader = XmlReader::new(cfg, &grammars);
    let mut w = Writer::new(Vec::new(), WriterConfig::new(opts, &grammars)).unwrap();
    let mut rest = xml.as_bytes();
    loop {
        let n = rest.len().min(chunk);
        rest = &rest[x.feed(&rest[..n])..];
        if rest.is_empty() {
            x.end_input();
        }
        if transcode(&mut x, &mut w).unwrap() == Status::End {
            break;
        }
    }
    let exi = w.into_sink();

    let mut r: Reader = Reader::new(ReaderConfig::new(&grammars)).unwrap();
    let mut out = XmlWriter::new(Vec::new(), XmlWriterConfig::new().prefixes(policy));
    for piece in exi.chunks(chunk) {
        assert_eq!(r.feed(piece), piece.len());
        while let Step::Event(e, _) = r.next().unwrap() {
            out.event(&e).unwrap();
        }
    }
    r.end_input();
    loop {
        match r.next().unwrap() {
            Step::Event(e, _) => out.event(&e).unwrap(),
            Step::End => break,
            Step::NeedInput => panic!("all input was given"),
        }
    }
    (exi.clone(), String::from_utf8(out.into_sink()).unwrap())
}

fn byte() -> exi::OptionsBuilder {
    Options::builder().coding(Coding::ByteAligned)
}

#[test]
fn learned_names_survive_growth_and_recursion() {
    let mut xml = String::from("<root>");
    for _ in 0..2 {
        for i in 0..96 {
            xml.push_str(&format!(
                r#"<line price="1" qty="2" sku="3"><n{i}/><line sku="4">x</line></line>"#
            ));
        }
    }
    xml.push_str("</root>");
    for chunk in [3, 4096] {
        let (_, back) = xml_exi_xml(
            &xml,
            byte().build().unwrap(),
            PrefixPolicy::Generate,
            chunk,
        );
        assert_eq!(back, xml);
    }
}

#[test]
fn plain_document() {
    let xml = r#"<doc><p class="x">one</p><p class="x">two &amp; three</p><empty/></doc>"#;
    for chunk in [1, 2, 7, 1000] {
        let (_, back) = xml_exi_xml(xml, byte().build().unwrap(), PrefixPolicy::Generate, chunk);
        assert_eq!(back, xml, "chunk {chunk}");
    }
}

/// The project logo (`exi-logo.svg`, shown in the README) round-trips exactly in every
/// coding this build has, and comes out smaller than its text.
#[test]
fn logo_svg() {
    let svg = include_str!("../exi-logo.svg");
    let mut codings = vec![Coding::ByteAligned];
    if cfg!(feature = "bit-packed") {
        codings.push(Coding::BitPacked);
    }
    if cfg!(feature = "compression") {
        codings.extend([Coding::PreCompression, Coding::Compression]);
    }
    for coding in codings {
        let opts = Options::builder()
            .coding(coding)
            .preserve(Preserve::PREFIXES | Preserve::COMMENTS)
            .build()
            .unwrap();
        let (exi, back) = xml_exi_xml(svg, opts, PrefixPolicy::FromEvents, 7);
        // Nothing after the root element is part of the document.
        assert_eq!(back, svg.trim_end(), "{coding:?}");
        assert!(exi.len() < svg.len(), "{coding:?}: {} octets", exi.len());
    }
}

#[test]
fn comments_pis_and_doctype() {
    let xml = r#"<!DOCTYPE doc [<!ENTITY e "x">]><!--c--><?pi data?><doc><!--in--><?p?>t</doc>"#;
    let opts = byte()
        .preserve(Preserve::COMMENTS | Preserve::PIS | Preserve::DTD)
        .build()
        .unwrap();
    let (_, back) = xml_exi_xml(xml, opts, PrefixPolicy::Generate, 3);
    assert_eq!(
        back,
        r#"<!DOCTYPE doc [<!ENTITY e "x">]><!--c--><?pi data?><doc><!--in--><?p?>t</doc>"#
    );
    // Without the flags they are dropped.
    let (_, back) = xml_exi_xml(xml, byte().build().unwrap(), PrefixPolicy::Generate, 3);
    assert_eq!(back, "<doc>t</doc>");
}

#[test]
fn namespaces_and_prefixes() {
    let xml = r#"<a:r xmlns:a="urn:a" xmlns:b="urn:b"><b:s b:t="1"/><a:s/></a:r>"#;
    let opts = byte().preserve(Preserve::PREFIXES).build().unwrap();
    let (_, back) = xml_exi_xml(xml, opts, PrefixPolicy::FromEvents, 5);
    assert_eq!(back, xml);
    let (_, back) = xml_exi_xml(xml, byte().build().unwrap(), PrefixPolicy::Generate, 5);
    assert_eq!(
        back,
        r#"<r xmlns="urn:a"><s xmlns="urn:b" xmlns:ns1="urn:b" ns1:t="1"/><s/></r>"#
    );
}

#[test]
fn fragments_and_header_options() {
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let set = GrammarSet::schemaless();
    let grammars = set.attach(&strings).unwrap();
    let opts = byte().fragment(true).build().unwrap();
    let mut w = Writer::new(
        Vec::new(),
        WriterConfig::new(opts, &grammars).header(Header::WithOptions { cookie: true }),
    )
    .unwrap();
    for i in 0..3 {
        w.start_element("m").unwrap();
        w.text(format!("{i}").as_str()).unwrap();
        w.end_element().unwrap();
    }
    w.end_document().unwrap();
    let exi = w.into_sink();
    assert!(exi.starts_with(b"$EXI"));
    let mut r: Reader = Reader::new(ReaderConfig::new(&grammars)).unwrap();
    r.feed(&exi);
    r.end_input();
    let mut texts = Vec::new();
    loop {
        match r.next().unwrap() {
            Step::Event(e, _) => {
                if let OwnedEvent::Characters(OwnedValue::Str(s)) = e.to_owned() {
                    texts.push(s.to_string());
                }
            }
            Step::End => break,
            Step::NeedInput => unreachable!(),
        }
    }
    assert_eq!(texts, ["0", "1", "2"]);
}

/// A schema with a typed value of each common kind: attributes `color` (enumeration),
/// `n` (an integer from 10 to 20) and `ok` (boolean), then elements `i` (integer), `d`
/// (decimal, nillable), `l` (list of integers) and `t` (date), all in `urn:t`.
fn typed_set() -> GrammarSet {
    const NS: &str = "urn:t";
    let mut b = GrammarSet::builder();
    let int = b.simple_type(None, Representation::Integer(IntegerRep::Signed));
    let small = b.simple_type(
        None,
        Representation::Integer(IntegerRep::Bounded { min: 10, max: 20 }),
    );
    let dec = b.simple_type(None, Representation::Decimal);
    let boolean = b.simple_type(None, Representation::Boolean { pattern: false });
    let date = b.simple_type(None, Representation::DateTime(exi::DateTimeKind::Date));
    let list = b.simple_type(None, Representation::List(int));
    let color = b.simple_type(
        None,
        Representation::Enumeration {
            values: vec!["red".into(), "green".into()].into(),
            base: int,
        },
    );
    let t_int = b.simple_content_type(None, int);
    let t_dec = b.simple_content_type(None, dec);
    let t_list = b.simple_content_type(None, list);
    let t_date = b.simple_content_type(None, date);
    let e_i = b.element(OwnedName::new(NS, "i"), t_int, false);
    let e_d = b.element(OwnedName::new(NS, "d"), t_dec, true);
    let e_l = b.element(OwnedName::new(NS, "l"), t_list, false);
    let e_t = b.element(OwnedName::new(NS, "t"), t_date, false);
    let root_t = b.complex_type(
        None,
        vec![
            vec![Prod::At {
                name: OwnedName::new("", "color"),
                ty: color,
                next: 1,
            }],
            vec![Prod::At {
                name: OwnedName::new("", "n"),
                ty: small,
                next: 2,
            }],
            vec![Prod::At {
                name: OwnedName::new("", "ok"),
                ty: boolean,
                next: 3,
            }],
            vec![Prod::Se {
                element: e_i,
                next: 4,
            }],
            vec![Prod::Se {
                element: e_d,
                next: 5,
            }],
            vec![Prod::Se {
                element: e_l,
                next: 6,
            }],
            vec![Prod::Se {
                element: e_t,
                next: 7,
            }],
            vec![Prod::EE],
        ],
    );
    let root = b.element(OwnedName::new(NS, "root"), root_t, false);
    b.global(root);
    b.build().unwrap()
}

#[test]
fn schema_informed_typed_values() {
    let set = typed_set();
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let grammars = set.attach(&strings).unwrap();
    let strict = byte().strict(true).build().unwrap();

    let xml = r#"<root xmlns="urn:t" ok="true" n="15" color="green"><i>-42</i><d>3.50</d><l> 1 2  3 </l><t>2026-11-22</t></root>"#;
    let mut x: XmlReader = XmlReader::new(XmlConfig::new(), &grammars);
    x.feed(xml.as_bytes());
    x.end_input();
    let mut w = Writer::new(Vec::new(), WriterConfig::new(strict, &grammars)).unwrap();
    transcode(&mut x, &mut w).unwrap();
    let exi = w.into_sink();

    let mut r: Reader = Reader::new(ReaderConfig::new(&grammars)).unwrap();
    r.feed(&exi);
    r.end_input();
    let mut out = XmlWriter::new(Vec::new(), XmlWriterConfig::new());
    let mut values = Vec::new();
    loop {
        match r.next().unwrap() {
            Step::Event(e, _) => {
                match e.to_owned() {
                    OwnedEvent::Attribute(_, v) | OwnedEvent::Characters(v) => values.push(v),
                    _ => {}
                }
                out.event(&e).unwrap();
            }
            Step::End => break,
            Step::NeedInput => unreachable!(),
        }
    }
    assert_eq!(
        values[0],
        OwnedValue::Enum {
            ordinal: 1,
            text: "green".into()
        }
    );
    assert_eq!(values[1], OwnedValue::Int(15));
    assert_eq!(values[2], OwnedValue::Bool(true));
    assert_eq!(values[3], OwnedValue::Int(-42));
    assert_eq!(
        values[4],
        OwnedValue::Decimal(exi::Decimal::new(false, 3, 5, 1))
    );
    assert_eq!(
        values[5],
        OwnedValue::List(vec![
            OwnedValue::Int(1),
            OwnedValue::Int(2),
            OwnedValue::Int(3)
        ])
    );
    assert_eq!(
        String::from_utf8(out.into_sink()).unwrap(),
        r#"<root xmlns="urn:t" color="green" n="15" ok="true"><i>-42</i><d>3.5</d><l>1 2 3</l><t>2026-11-22</t></root>"#
    );
}

#[test]
fn string_table_hits_across_elements() {
    let xml = "<r><a>same</a><b>same</b><a>same</a><a>other</a></r>";
    let (exi, back) = xml_exi_xml(xml, byte().build().unwrap(), PrefixPolicy::Generate, 1);
    assert_eq!(back, xml);
    // "same" travels once as a literal.
    assert_eq!(exi.windows(4).filter(|w| *w == b"same").count(), 1);
}

#[test]
fn self_contained_elements() {
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let set = GrammarSet::schemaless();
    let grammars = set.attach(&strings).unwrap();
    let opts = byte().self_contained(true).build().unwrap();
    let mut w = Writer::new(
        Vec::new(),
        WriterConfig::new(opts.clone(), &grammars).header(Header::Bare { cookie: false }),
    )
    .unwrap();
    // <r><a k="v">x</a><s k="v"><a>x</a></s><a>x</a></r> with <s> self-contained.
    w.start_element("r").unwrap();
    w.start_element("a").unwrap();
    w.attribute("k", "v").unwrap();
    w.text("x").unwrap();
    w.end_element().unwrap();
    w.start_element("s").unwrap();
    w.event(&exi::Event::SelfContained).unwrap();
    w.attribute("k", "v").unwrap();
    w.start_element("a").unwrap();
    w.text("x").unwrap();
    w.end_element().unwrap();
    w.end_element().unwrap();
    w.start_element("a").unwrap();
    w.text("x").unwrap();
    w.end_element().unwrap();
    w.end_element().unwrap();
    w.end_document().unwrap();
    let exi = w.into_sink();
    // Inside <s> the tables start again, so "x" and "v" travel as literals a second time.
    assert_eq!(exi.windows(2).filter(|p| *p == [0x03, b'x']).count(), 2);
    assert_eq!(exi.windows(2).filter(|p| *p == [0x03, b'v']).count(), 2);

    let mut r: Reader = Reader::new(ReaderConfig::new(&grammars).options(opts)).unwrap();
    r.feed(&exi);
    r.end_input();
    let mut events = Vec::new();
    loop {
        match r.next().unwrap() {
            Step::Event(e, meta) => events.push((e.to_owned(), meta.depth)),
            Step::End => break,
            Step::NeedInput => unreachable!(),
        }
    }
    let n = |l: &str| OwnedName::new("", l);
    let s = |t: &str| OwnedValue::Str(t.into());
    use OwnedEvent::*;
    assert_eq!(
        events,
        [
            (StartDocument, 0),
            (StartElement(n("r")), 1),
            (StartElement(n("a")), 2),
            (Attribute(n("k"), s("v")), 2),
            (Characters(s("x")), 2),
            (EndElement(n("a")), 1),
            (StartElement(n("s")), 2),
            (SelfContained, 2),
            (Attribute(n("k"), s("v")), 2),
            (StartElement(n("a")), 3),
            (Characters(s("x")), 3),
            (EndElement(n("a")), 2),
            (EndElement(n("s")), 1),
            (StartElement(n("a")), 2),
            (Characters(s("x")), 2),
            (EndElement(n("a")), 1),
            (EndElement(n("r")), 0),
            (EndDocument, 0),
        ]
    );
}

/// The five predefined entities, character references, CDATA and line ends. Text that
/// needs escaping is escaped once on the way out, and reading the output again gives
/// the same output.
#[test]
fn escapes_cdata_and_line_ends() {
    // In attributes, references keep their character and literal tab, LF and CR become
    // spaces; in content, CR LF becomes LF and CDATA becomes text.
    let xml = "<d a=\"&lt;&gt;&quot;&apos;&amp;&#10;&#9;&#13;\" b=\"t\tx\ny\"><![CDATA[<x>&]]>&#x1F600;&gt;\r\n]]&gt;</d>";
    let want = "<d a=\"&lt;>&quot;'&amp;&#10;&#9;&#13;\" b=\"t x y\">&lt;x&gt;&amp;😀&gt;\n]]&gt;</d>";
    for chunk in [1, 2, 3, 1000] {
        let (_, back) = xml_exi_xml(xml, byte().build().unwrap(), PrefixPolicy::Generate, chunk);
        assert_eq!(back, want, "chunk {chunk}");
        let (_, again) = xml_exi_xml(&back, byte().build().unwrap(), PrefixPolicy::Generate, chunk);
        assert_eq!(again, want, "chunk {chunk}, read again");
    }
}

/// Multi-byte characters in names, values, text, comments and PIs, read one octet at a
/// time and more.
#[test]
fn multibyte_characters_in_pieces() {
    let xml = "<d é=\"é\"><日本>€😀</日本><!--ü--><?p ü?></d>";
    let opts = byte().preserve(Preserve::COMMENTS | Preserve::PIS).build().unwrap();
    for chunk in [1, 2, 3, 5, 1000] {
        let (_, back) = xml_exi_xml(xml, opts.clone(), PrefixPolicy::Generate, chunk);
        assert_eq!(back, xml, "chunk {chunk}");
    }
}

/// A prefix bound again to another URI, and the default namespace undeclared. With
/// prefixes kept, an element takes the prefix of its own NS event marked
/// `local_element_ns`, also when its SE comes right after its parent's SE or NS events.
#[test]
fn rebound_prefixes_and_undeclared_defaults() {
    let keep = byte().preserve(Preserve::PREFIXES).build().unwrap();
    for xml in [
        r#"<p:a xmlns:p="urn:1"><p:b xmlns:p="urn:2" p:x="1"/><p:c/></p:a>"#,
        r#"<r><p:b xmlns:p="urn:2"/></r>"#,
        r#"<p:a xmlns:p="urn:1" k="v"><p:c/><p:b xmlns:p="urn:2"><p:d/></p:b></p:a>"#,
        r#"<a xmlns="urn:1"><b xmlns=""><c/></b><d/></a>"#,
    ] {
        for chunk in [1, 1000] {
            let (_, back) = xml_exi_xml(xml, keep.clone(), PrefixPolicy::FromEvents, chunk);
            assert_eq!(back, xml, "chunk {chunk}");
        }
    }
    // Without prefixes, the writer makes its own declarations.
    let plain = byte().build().unwrap();
    let (_, back) = xml_exi_xml(
        r#"<p:a xmlns:p="urn:1"><p:b xmlns:p="urn:2" p:x="1"/><p:c/></p:a>"#,
        plain.clone(),
        PrefixPolicy::Generate,
        1000,
    );
    assert_eq!(
        back,
        r#"<a xmlns="urn:1"><b xmlns="urn:2" xmlns:ns1="urn:2" ns1:x="1"/><c/></a>"#
    );
    let xml = r#"<a xmlns="urn:1"><b xmlns=""><c/></b><d/></a>"#;
    let (_, back) = xml_exi_xml(xml, plain, PrefixPolicy::Generate, 1000);
    assert_eq!(back, xml);
}

/// References to entities the reader does not expand (an external entity, or an
/// undeclared one when there is an external subset) are kept with `Preserve.dtd`, and
/// dropped without it.
#[test]
fn entity_references() {
    let dtd = byte().preserve(Preserve::DTD).build().unwrap();
    for (xml, reference) in [
        (r#"<!DOCTYPE doc [<!ENTITY e SYSTEM "e.xml">]><doc>a&e;b</doc>"#, "&e;"),
        (r#"<!DOCTYPE doc SYSTEM "d.dtd"><doc>a&u;b</doc>"#, "&u;"),
    ] {
        for chunk in [1, 1000] {
            let (_, back) = xml_exi_xml(xml, dtd.clone(), PrefixPolicy::Generate, chunk);
            assert_eq!(back, xml, "chunk {chunk}");
        }
        let (_, back) = xml_exi_xml(xml, byte().build().unwrap(), PrefixPolicy::Generate, 7);
        assert_eq!(back, "<doc>ab</doc>", "without {reference}");
    }
}

/// With `Preserve.lexicalValues` typed values travel as their text, exactly as given;
/// without it they come back in canonical form.
#[test]
fn lexical_values_survive() {
    let set = typed_set();
    let xml = r#"<root xmlns="urn:t" ok="1" n="+15" color="green"><i>-042</i><d>3.50</d><l> 1 2  3 </l><t>2026-11-22</t></root>"#;
    // The schema's attribute order, the input's values.
    let exact = r#"<root xmlns="urn:t" color="green" n="+15" ok="1"><i>-042</i><d>3.50</d><l> 1 2  3 </l><t>2026-11-22</t></root>"#;
    for strict in [true, false] {
        let opts = byte()
            .strict(strict)
            .preserve(Preserve::LEXICAL_VALUES)
            .build()
            .unwrap();
        let (_, back) = xml_exi_xml_with(&set, xml, opts, PrefixPolicy::Generate, 3);
        assert_eq!(back, exact, "strict {strict}");
    }
    let opts = byte().strict(true).build().unwrap();
    let (_, back) = xml_exi_xml_with(&set, xml, opts, PrefixPolicy::Generate, 3);
    assert_eq!(
        back,
        r#"<root xmlns="urn:t" color="green" n="15" ok="true"><i>-42</i><d>3.5</d><l>1 2 3</l><t>2026-11-22</t></root>"#
    );
}

#[test]
fn builtin_xsi_attributes_precede_the_others() -> exi::Result<()> {
    let xsi = "http://www.w3.org/2001/XMLSchema-instance";
    let set = GrammarSet::schemaless();
    let strings = GlobalStrings::new(GlobalConfig::new())?;
    let g = set.attach(&strings)?;
    let opts = byte().build()?;
    let write = |whole| -> exi::Result<Vec<u8>> {
        let mut w = Writer::new(Vec::new(), WriterConfig::new(opts.clone(), &g))?;
        let attrs = [
            (exi::Name::local("z"), exi::Value::Str("1")),
            (exi::Name::new(xsi, "nil"), exi::Value::Str("false")),
            (exi::Name::local("a"), exi::Value::Str("2")),
            (exi::Name::new(xsi, "type"), exi::Value::Str("missing:t")),
        ];
        if whole {
            w.write_tag(exi::Name::local("r"), &[], &attrs)?;
        } else {
            w.start_element("r")?;
            for (name, value) in attrs {
                w.attribute(name, value)?;
            }
        }
        w.end_element()?;
        w.end_document()?;
        Ok(w.into_sink())
    };
    let bytes = write(true)?;
    assert_eq!(bytes, write(false)?);
    let mut r: Reader = Reader::new(ReaderConfig::new(&g))?;
    r.feed(&bytes);
    r.end_input();
    let mut attrs = Vec::new();
    while let Step::Event(e, _) = r.next()? {
        if let OwnedEvent::Attribute(name, value) = e.to_owned() {
            if name.as_name().is(xsi, "type") {
                assert_eq!(value, OwnedValue::QName(OwnedName::new("", "missing:t")));
            }
            attrs.push(name.as_name().local_name().to_owned());
        }
    }
    assert_eq!(attrs, ["type", "nil", "z", "a"]);
    Ok(())
}

/// Schema-less streams write `xsi:type` as a QName, so a value that is
/// not one is refused (found by fuzzing: `"p:a b"` was written with the
/// local name `a b`).
#[test]
fn xsi_type_must_be_a_qname() -> exi::Result<()> {
    let xsi = "http://www.w3.org/2001/XMLSchema-instance";
    let strings = GlobalStrings::new(GlobalConfig::new())?;
    let set = GrammarSet::schemaless();
    let g = set.attach(&strings)?;
    let opts = Options::builder().coding(Coding::ByteAligned).build()?;
    for (value, ok) in [("p:t", true), (" p:t ", true), ("p:a b", false), ("p:", false), ("p:a:b", false)] {
        let mut w = Writer::new(Vec::new(), WriterConfig::new(opts.clone(), &g))?;
        w.start_element("e")?;
        w.namespace("p", "urn:p")?;
        let r = w.attribute((xsi, "type"), value).and_then(|_| w.end_element());
        assert_eq!(r.is_ok(), ok, "{value:?}: {r:?}");
    }
    Ok(())
}
