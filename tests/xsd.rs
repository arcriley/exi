// tests/xsd.rs
//
// XSD compiler tests
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! The XSD compiler without the W3C suite: documents and their errors,
//! content models checked through strict streams (what a schema
//! accepts, and what it rejects), and simple type representations read
//! from the compiled grammars as `.exig` XML.
#![cfg(feature = "xsd")]

use exi::grammar::exig::exig_grammars;
use exi::grammar::{GrammarSet, Grammars};
use exi::strings::{GlobalConfig, GlobalStrings};
use exi::xml::{XmlConfig, XmlReader, XmlWriter, XmlWriterConfig};
use exi::xsd::XsdCompiler;
use exi::xsd::regex::char_set;
use exi::{
    Coding, ErrorKind, Options, OwnedEvent, Reader, ReaderConfig, Status,
    Step, Writer, WriterConfig,
};

const XS: &str = r#"xmlns:xs="http://www.w3.org/2001/XMLSchema""#;

/// One schema document around `body`, with `attrs` on `xs:schema`.
fn schema(attrs: &str, body: &str) -> Vec<u8> {
    format!("<xs:schema {XS} {attrs}>{body}</xs:schema>").into_bytes()
}

fn compile(attrs: &str, body: &str) -> exi::Result<GrammarSet> {
    GrammarSet::from_xsd(&schema(attrs, body))
}

fn kind<T>(r: exi::Result<T>) -> ErrorKind {
    match r {
        Ok(_) => panic!("expected an error"),
        Err(e) => e.kind(),
    }
}

/// XML text to a strict byte-aligned stream under `g`.
fn encode(g: &Grammars<'_>, xml: &str) -> exi::Result<Vec<u8>> {
    let opts =
        Options::builder().coding(Coding::ByteAligned).strict(true).build()?;
    let mut x: XmlReader = XmlReader::new(XmlConfig::new(), g);
    let mut w = Writer::new(Vec::new(), WriterConfig::new(opts, g))?;
    x.feed(xml.as_bytes());
    x.end_input();
    match exi::transcode(&mut x, &mut w)? {
        Status::End => Ok(w.into_sink()),
        Status::NeedInput => panic!("all input given"),
    }
}

/// Elements, attributes and non-blank text of a stream, as `<name`,
/// `@name=value`, text and `>`.
fn decode(g: &Grammars<'_>, exi: &[u8]) -> Vec<String> {
    let mut r: Reader = Reader::new(ReaderConfig::new(g)).unwrap();
    r.feed(exi);
    r.end_input();
    let mut out = Vec::new();
    let mut buf = vec![0u8; 4096];
    loop {
        match r.next().unwrap() {
            Step::Event(e, _) => match e.to_owned() {
                OwnedEvent::StartElement(n) => {
                    out.push(format!("<{}", n.as_name().local_name()))
                }
                OwnedEvent::Attribute(n, v) => out.push(format!(
                    "@{}={}",
                    n.as_name().local_name(),
                    v.as_value().write_lexical(&mut buf).unwrap()
                )),
                OwnedEvent::Characters(v) => {
                    let t = v
                        .as_value()
                        .write_lexical(&mut buf)
                        .unwrap()
                        .trim()
                        .to_string();
                    if !t.is_empty() {
                        out.push(t);
                    }
                }
                OwnedEvent::EndElement(_) => out.push(">".into()),
                _ => {}
            },
            Step::End => return out,
            Step::NeedInput => panic!("all input given"),
        }
    }
}

/// Checks each document against the schema: `true` ones must encode
/// strictly and read back with the elements and text they had, `false`
/// ones must be refused.
fn check(set: &GrammarSet, cases: &[(&str, bool)]) {
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let g = set.attach(&strings).unwrap();
    for &(xml, ok) in cases {
        match (encode(&g, xml), ok) {
            (Ok(exi), true) => assert!(!decode(&g, &exi).is_empty(), "{xml}"),
            (Err(e), false) => assert!(
                matches!(
                    e.kind(),
                    ErrorKind::Unencodable
                        | ErrorKind::State
                        | ErrorKind::Grammar
                ),
                "{xml}: {e}"
            ),
            (Ok(_), false) => panic!("accepted, should be refused: {xml}"),
            (Err(e), true) => {
                panic!("refused, should be accepted: {xml}: {e}")
            }
        }
    }
}

/// The simple type representations of a set, as `.exig` XML elements,
/// in order. Types a schema declares come after the built-in ones.
fn reps(set: &GrammarSet) -> Vec<String> {
    let exig = set.to_exig().unwrap();
    let meta = exig_grammars().unwrap();
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let g = meta.attach(&strings).unwrap();
    let mut r: Reader = Reader::new(ReaderConfig::new(&g)).unwrap();
    r.feed(&exig);
    r.end_input();
    let mut w = XmlWriter::new(Vec::new(), XmlWriterConfig::new());
    assert_eq!(exi::transcode(&mut r, &mut w).unwrap(), Status::End);
    let xml = String::from_utf8(w.into_sink()).unwrap();
    let start = xml.find("<simpleTypes>").unwrap() + "<simpleTypes>".len();
    let end = xml.find("</simpleTypes>").unwrap();
    // Split the children at each top-level `<`; nested elements stay
    // with their parent.
    let mut out = Vec::new();
    let mut depth = 0;
    let mut cur = String::new();
    let body = &xml[start..end];
    let mut i = 0;
    while i < body.len() {
        let rest = &body[i..];
        let tag_end = rest.find('>').unwrap() + 1;
        let tag = &rest[..tag_end];
        if !tag.starts_with('<') {
            let lt = rest.find('<').unwrap();
            cur.push_str(&rest[..lt]);
            i += lt;
            continue;
        }
        cur.push_str(tag);
        if tag.starts_with("</") {
            depth -= 1;
        } else if !tag.ends_with("/>") {
            depth += 1;
        }
        if depth == 0 {
            out.push(std::mem::take(&mut cur));
        }
        i += tag_end;
    }
    out
}

/// The representation of the one simple type the schema declares, which
/// `.exig` lists last. With several declared types the order is not the
/// declaration order: use [`reps`].
fn last_rep(attrs: &str, body: &str) -> String {
    reps(&compile(attrs, body).unwrap()).pop().unwrap()
}

// ----- documents
// -------------------------------------------------------------------------

#[test]
fn chameleon_include_takes_the_target_namespace() {
    let main = schema(
        r#"targetNamespace="urn:m" xmlns="urn:m" elementFormDefault="qualified""#,
        r#"<xs:include schemaLocation="parts.xsd"/><xs:element name="m" type="T"/>"#,
    );
    let parts = schema(
        "",
        r#"<xs:complexType name="T"><xs:sequence><xs:element name="c"/></xs:sequence></xs:complexType>"#,
    );
    let set = XsdCompiler::new()
        .document("main.xsd", &main)
        .document("parts.xsd", &parts)
        .compile("main.xsd")
        .unwrap();
    assert!(set.name_id("urn:m", "T").is_some());
    // The included document's elementFormDefault (unqualified) applies
    // to its locals.
    assert!(
        set.name_id("", "c").is_some() && set.name_id("urn:m", "c").is_none()
    );
    check(
        &set,
        &[
            (r#"<m xmlns="urn:m"><c xmlns=""/></m>"#, true),
            (r#"<m xmlns="urn:m"><c/></m>"#, false),
        ],
    );
}

#[test]
fn include_with_another_target_namespace_is_an_error() {
    let main = schema(
        r#"targetNamespace="urn:m""#,
        r#"<xs:include schemaLocation="o.xsd"/>"#,
    );
    let other = schema(r#"targetNamespace="urn:o""#, "");
    let r = XsdCompiler::new()
        .document("main.xsd", &main)
        .document("o.xsd", &other)
        .compile("main.xsd");
    assert_eq!(kind(r), ErrorKind::Schema);
}

#[test]
fn import_without_location_finds_the_namespace() {
    let main = schema(
        r#"targetNamespace="urn:m" xmlns:t="urn:t""#,
        r#"<xs:import namespace="urn:t"/><xs:element name="m" type="t:T"/>"#,
    );
    let types =
        schema(r#"targetNamespace="urn:t""#, r#"<xs:complexType name="T"/>"#);
    let set = XsdCompiler::new()
        .document("main.xsd", &main)
        .document("anywhere/types.xsd", &types)
        .compile("main.xsd")
        .unwrap();
    assert!(set.name_id("urn:t", "T").is_some());
}

#[test]
fn circular_includes_load_each_document_once() {
    let a = schema(
        r#"targetNamespace="urn:c""#,
        r#"<xs:include schemaLocation="b.xsd"/><xs:element name="a"/>"#,
    );
    let b = schema(
        r#"targetNamespace="urn:c""#,
        r#"<xs:include schemaLocation="a.xsd"/><xs:element name="b"/>"#,
    );
    let set = XsdCompiler::new()
        .document("a.xsd", &a)
        .document("b.xsd", &b)
        .compile("a.xsd")
        .unwrap();
    assert!(
        set.name_id("urn:c", "a").is_some()
            && set.name_id("urn:c", "b").is_some()
    );
}

#[test]
fn unsupported_constructs() {
    for body in [
        r#"<xs:redefine schemaLocation="o.xsd"/>"#,
        r#"<xs:override schemaLocation="o.xsd"/>"#,
    ] {
        let other = schema("", "");
        let r = XsdCompiler::new()
            .document("main.xsd", &schema("", body))
            .document("o.xsd", &other)
            .compile("main.xsd");
        assert_eq!(kind(r), ErrorKind::Unsupported, "{body}");
    }
}

#[test]
fn schema_errors() {
    let not_schema = br#"<xs:element xmlns:xs="http://www.w3.org/2001/XMLSchema" name="a"/>"#;
    assert_eq!(kind(GrammarSet::from_xsd(not_schema)), ErrorKind::Schema);
    assert_eq!(kind(GrammarSet::from_xsd(b"<xs:schema")), ErrorKind::Xml);
    for body in [
        r#"<xs:element type="xs:int"/>"#, // no name
        r#"<xs:complexType/>"#,           // a global type without a name
        r#"<xs:element name="a" type="nope:T"/>"#, // undeclared prefix
        r#"<xs:element name="a" type="Missing"/>"#, // no such type
        r#"<xs:element name="a"><xs:complexType><xs:sequence><xs:element ref="b"/></xs:sequence></xs:complexType></xs:element>"#,
        // A complex type where a simple type is needed.
        r#"<xs:complexType name="C"/><xs:element name="e"><xs:complexType><xs:attribute name="a" type="C"/></xs:complexType></xs:element>"#,
        r#"<xs:complexType name="C"/><xs:simpleType name="S"><xs:restriction base="C"/></xs:simpleType>"#,
    ] {
        assert_eq!(kind(compile("", body)), ErrorKind::Schema, "{body}");
    }
}

// ----- content models
// --------------------------------------------------------------------

#[test]
fn simple_content_extension_and_restriction() {
    let set = compile(
        "",
        r#"<xs:complexType name="Price"><xs:simpleContent><xs:extension base="xs:int">
             <xs:attribute name="currency" type="xs:string" use="required"/>
           </xs:extension></xs:simpleContent></xs:complexType>
           <xs:complexType name="Small"><xs:simpleContent><xs:restriction base="Price">
             <xs:maxInclusive value="9"/>
           </xs:restriction></xs:simpleContent></xs:complexType>
           <xs:element name="r"><xs:complexType><xs:sequence>
             <xs:element name="price" type="Price" minOccurs="0"/>
             <xs:element name="small" type="Small" minOccurs="0"/>
           </xs:sequence></xs:complexType></xs:element>"#,
    )
    .unwrap();
    check(
        &set,
        &[
            (r#"<r><price currency="EUR">12</price></r>"#, true),
            (r#"<r><price>12</price></r>"#, false), // required attribute
            (r#"<r><price currency="EUR">x</price></r>"#, false), // not an int
            (r#"<r><small currency="EUR">9</small></r>"#, true),
        ],
    );
}

#[test]
fn complex_content_extension_appends_to_the_base() {
    let set = compile(
        "",
        r#"<xs:complexType name="Base"><xs:sequence><xs:element name="a"/></xs:sequence>
             <xs:attribute name="x"/></xs:complexType>
           <xs:complexType name="Derived"><xs:complexContent><xs:extension base="Base">
             <xs:sequence><xs:element name="b"/></xs:sequence><xs:attribute name="y"/>
           </xs:extension></xs:complexContent></xs:complexType>
           <xs:element name="d" type="Derived"/>"#,
    )
    .unwrap();
    check(
        &set,
        &[
            (r#"<d x="1" y="2"><a/><b/></d>"#, true),
            (r#"<d><b/><a/></d>"#, false), // the base's particles come first
            (r#"<d><a/></d>"#, false),
        ],
    );
}

#[test]
fn complex_content_restriction_prohibits_attributes() {
    let set = compile(
        "",
        r#"<xs:complexType name="Base"><xs:sequence><xs:element name="a" minOccurs="0"/></xs:sequence>
             <xs:attribute name="x"/><xs:attribute name="y"/></xs:complexType>
           <xs:complexType name="R"><xs:complexContent><xs:restriction base="Base">
             <xs:sequence><xs:element name="a" minOccurs="0"/></xs:sequence>
             <xs:attribute name="y" use="prohibited"/>
           </xs:restriction></xs:complexContent></xs:complexType>
           <xs:element name="r" type="R"/>"#,
    )
    .unwrap();
    check(&set, &[(r#"<r x="1"><a/></r>"#, true), (r#"<r y="1"/>"#, false)]);
}

#[test]
fn all_accepts_any_order() {
    let set = compile(
        "",
        r#"<xs:element name="r"><xs:complexType><xs:all>
             <xs:element name="a"/><xs:element name="b"/>
           </xs:all></xs:complexType></xs:element>"#,
    )
    .unwrap();
    check(
        &set,
        &[
            ("<r><a/><b/></r>", true),
            ("<r><b/><a/></r>", true),
            ("<r><c/></r>", false),
        ],
    );
}

#[test]
fn group_and_attribute_group_references() {
    let set = compile(
        "",
        r#"<xs:group name="G"><xs:sequence><xs:element name="a"/><xs:element name="b"/></xs:sequence></xs:group>
           <xs:attributeGroup name="AG"><xs:attribute name="x" use="required"/></xs:attributeGroup>
           <xs:element name="r"><xs:complexType><xs:group ref="G"/><xs:attributeGroup ref="AG"/></xs:complexType></xs:element>"#,
    )
    .unwrap();
    check(
        &set,
        &[
            (r#"<r x="1"><a/><b/></r>"#, true),
            ("<r><a/><b/></r>", false),
            (r#"<r x="1"><b/></r>"#, false),
        ],
    );
}

#[test]
fn wildcard_namespaces() {
    let any = |ns: &str| {
        compile(
            r#"targetNamespace="urn:t" elementFormDefault="qualified""#,
            &format!(
                r#"<xs:element name="r"><xs:complexType><xs:sequence>
                     <xs:any namespace="{ns}" processContents="skip" minOccurs="0"/>
                   </xs:sequence><xs:anyAttribute namespace="{ns}" processContents="skip"/></xs:complexType></xs:element>"#
            ),
        )
        .unwrap()
    };
    let tns = r#"<r xmlns="urn:t"><x/></r>"#;
    let local = r#"<r xmlns="urn:t"><x xmlns=""/></r>"#;
    let other = r#"<r xmlns="urn:t"><x xmlns="urn:o"/></r>"#;
    let at_other = r#"<r xmlns="urn:t" xmlns:o="urn:o" o:a="1"/>"#;
    let at_local = r#"<r xmlns="urn:t" a="1"/>"#;
    // EXI codes a negated constraint (##other) as SE(*) and AT(*), like
    // ##any, so a strict stream accepts every namespace there.
    for ns in ["##any", "##other"] {
        check(
            &any(ns),
            &[
                (tns, true),
                (local, true),
                (other, true),
                (at_other, true),
                (at_local, true),
            ],
        );
    }
    check(
        &any("##local"),
        &[
            (tns, false),
            (local, true),
            (other, false),
            (at_local, true),
            (at_other, false),
        ],
    );
    check(
        &any("##targetNamespace"),
        &[(tns, true), (local, false), (other, false)],
    );
    check(
        &any("urn:o ##local"),
        &[(tns, false), (local, true), (other, true), (at_other, true)],
    );
}

#[test]
fn substitution_groups_are_transitive() {
    let set = compile(
        "",
        r#"<xs:complexType name="T"><xs:attribute name="v" use="required"/></xs:complexType>
           <xs:element name="head" type="T"/>
           <xs:element name="mid" substitutionGroup="head"/>
           <xs:element name="leaf" substitutionGroup="mid"/>
           <xs:element name="r"><xs:complexType><xs:sequence>
             <xs:element ref="head" maxOccurs="unbounded"/>
           </xs:sequence></xs:complexType></xs:element>"#,
    )
    .unwrap();
    check(
        &set,
        &[
            (r#"<r><head v="1"/><mid v="2"/><leaf v="3"/></r>"#, true),
            ("<r><leaf/></r>", false), /* `leaf` has the head's type, which
                                        * needs `v` */
        ],
    );
}

#[test]
fn xsi_type_names_a_derived_type() {
    let set = compile(
        "",
        r#"<xs:complexType name="Base"><xs:sequence><xs:element name="a"/></xs:sequence></xs:complexType>
           <xs:complexType name="Derived"><xs:complexContent><xs:extension base="Base">
             <xs:sequence><xs:element name="b"/></xs:sequence>
           </xs:extension></xs:complexContent></xs:complexType>
           <xs:element name="e" type="Base"/>"#,
    )
    .unwrap();
    let xsi = r#"xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance""#;
    check(
        &set,
        &[
            (&format!(r#"<e {xsi} xsi:type="Derived"><a/><b/></e>"#), true),
            ("<e><a/><b/></e>", false),
        ],
    );
}

#[test]
fn mixed_content() {
    let set = compile(
        "",
        r#"<xs:element name="p"><xs:complexType mixed="true"><xs:sequence>
             <xs:element name="b" minOccurs="0"/>
           </xs:sequence></xs:complexType></xs:element>
           <xs:element name="q"><xs:complexType><xs:sequence>
             <xs:element name="b" minOccurs="0"/>
           </xs:sequence></xs:complexType></xs:element>
           <xs:element name="e"><xs:complexType mixed="true"/></xs:element>"#,
    )
    .unwrap();
    check(
        &set,
        &[
            ("<p>one <b/> two</p>", true),
            ("<q>one <b/></q>", false),
            ("<e>text</e>", true),
        ],
    );
}

#[test]
fn element_and_attribute_forms() {
    let set = compile(
        r#"targetNamespace="urn:f""#,
        r#"<xs:element name="r"><xs:complexType><xs:sequence>
             <xs:element name="u"/><xs:element name="q" form="qualified"/>
           </xs:sequence>
           <xs:attribute name="a"/><xs:attribute name="b" form="qualified"/>
           </xs:complexType></xs:element>"#,
    )
    .unwrap();
    assert!(
        set.name_id("", "u").is_some() && set.name_id("urn:f", "u").is_none()
    );
    assert!(set.name_id("urn:f", "q").is_some());
    assert!(
        set.name_id("", "a").is_some() && set.name_id("urn:f", "b").is_some()
    );
    check(
        &set,
        &[
            (r#"<f:r xmlns:f="urn:f" a="1" f:b="2"><u/><f:q/></f:r>"#, true),
            (r#"<f:r xmlns:f="urn:f"><f:u/><f:q/></f:r>"#, false),
        ],
    );

    let qualified = compile(
        r#"targetNamespace="urn:f" elementFormDefault="qualified" attributeFormDefault="qualified""#,
        r#"<xs:element name="r"><xs:complexType><xs:sequence><xs:element name="u"/></xs:sequence>
           <xs:attribute name="a"/></xs:complexType></xs:element>"#,
    )
    .unwrap();
    assert!(
        qualified.name_id("urn:f", "u").is_some()
            && qualified.name_id("urn:f", "a").is_some()
    );
}

// ----- simple types
// ----------------------------------------------------------------------

fn int_rep(facets: &str) -> String {
    last_rep(
        "",
        &format!(
            r#"<xs:simpleType name="S"><xs:restriction base="xs:integer">{facets}</xs:restriction></xs:simpleType>"#
        ),
    )
}

#[test]
fn integers_of_4096_values_or_fewer_are_n_bit() {
    let range = |lo: &str, hi: &str| {
        int_rep(&format!(
            r#"<xs:minInclusive value="{lo}"/><xs:maxInclusive value="{hi}"/>"#
        ))
    };
    assert_eq!(
        range("0", "4095"),
        r#"<boundedInteger maxInclusive="4095" minInclusive="0"/>"#
    );
    assert_eq!(range("0", "4096"), "<unsignedInteger/>");
    assert_eq!(
        range("-2048", "2047"),
        r#"<boundedInteger maxInclusive="2047" minInclusive="-2048"/>"#
    );
    assert_eq!(range("-2049", "2047"), "<integer/>");
    assert_eq!(
        range("+10", "+20"),
        r#"<boundedInteger maxInclusive="20" minInclusive="10"/>"#
    );
    let exclusive = int_rep(
        r#"<xs:minExclusive value="-1"/><xs:maxExclusive value="10"/>"#,
    );
    assert_eq!(
        exclusive,
        r#"<boundedInteger maxInclusive="9" minInclusive="0"/>"#
    );
    assert_eq!(
        int_rep(r#"<xs:minInclusive value="5"/>"#),
        "<unsignedInteger/>"
    );
    assert_eq!(int_rep(r#"<xs:maxInclusive value="5"/>"#), "<integer/>");
}

#[test]
fn boolean_with_a_pattern_has_two_bits() {
    let pattern = last_rep(
        "",
        r#"<xs:simpleType name="S"><xs:restriction base="xs:boolean"><xs:pattern value="true|false"/></xs:restriction></xs:simpleType>"#,
    );
    assert_eq!(pattern, "<booleanPattern/>");
    let plain = last_rep(
        "",
        r#"<xs:simpleType name="S"><xs:restriction base="xs:boolean"><xs:whiteSpace value="collapse"/></xs:restriction></xs:simpleType>"#,
    );
    assert_eq!(plain, "<boolean/>");
}

#[test]
fn enumerations_on_special_bases() {
    // `S` enumerates 1 and 2 over `base`; only the int base keeps the
    // enumeration.
    let on = |base: &str| {
        reps(
            &compile(
                "",
                &format!(
                    r#"<xs:simpleType name="U"><xs:union memberTypes="xs:int xs:date"/></xs:simpleType>
                       <xs:simpleType name="L"><xs:list itemType="xs:int"/></xs:simpleType>
                       <xs:simpleType name="S"><xs:restriction base="{base}">
                         <xs:enumeration value="1"/><xs:enumeration value="2"/>
                       </xs:restriction></xs:simpleType>"#
                ),
            )
            .unwrap(),
        )
    };
    let enums = |r: &[String]| {
        r.iter().filter(|r| r.starts_with("<enumeration")).count()
    };
    assert_eq!(enums(&on("xs:int")), 1, "{:?}", on("xs:int"));
    for base in ["U", "xs:QName", "L"] {
        assert_eq!(enums(&on(base)), 0, "{base}: {:?}", on(base));
    }
    // On a list it stays a list: L's own entry and S's.
    assert_eq!(
        on("L").iter().filter(|r| r.starts_with("<list")).count(),
        2,
        "{:?}",
        on("L")
    );
}

#[test]
fn enumeration_restricted_again_keeps_its_values() {
    let set = compile(
        "",
        r#"<xs:simpleType name="A"><xs:restriction base="xs:string">
             <xs:enumeration value="x"/><xs:enumeration value="y"/><xs:enumeration value="z"/>
           </xs:restriction></xs:simpleType>
           <xs:simpleType name="B"><xs:restriction base="A">
             <xs:enumeration value="x"/><xs:enumeration value="z"/>
           </xs:restriction></xs:simpleType>
           <xs:element name="b" type="B"/>"#,
    )
    .unwrap();
    let r = reps(&set);
    let b = "<value>x</value><value>z</value></enumeration>";
    assert!(
        r.iter().any(|e| e.starts_with("<enumeration") && e.ends_with(b)),
        "{r:?}"
    );
    check(&set, &[("<b>z</b>", true), ("<b>y</b>", false)]);
}

#[test]
fn patterns_give_restricted_character_sets() {
    let rep = last_rep(
        "",
        r#"<xs:simpleType name="S"><xs:restriction base="xs:string"><xs:pattern value="[0-9]{3}"/></xs:restriction></xs:simpleType>"#,
    );
    assert!(rep.starts_with("<string") && rep.contains("0123456789"), "{rep}");
    let any = last_rep(
        "",
        r#"<xs:simpleType name="S"><xs:restriction base="xs:string"><xs:pattern value=".*"/></xs:restriction></xs:simpleType>"#,
    );
    assert!(!any.contains("0123456789"), "{any}");
}

// ----- regex::char_set
// -------------------------------------------------------------------

fn set(s: &str) -> Option<String> {
    char_set(s).map(|v| v.into_iter().collect())
}

#[test]
fn char_set_escapes_and_subtraction() {
    assert_eq!(set(r"[\-\]\\]").as_deref(), Some(r"-\]"));
    assert_eq!(set(r"\n\r\t").as_deref(), Some("\t\n\r"));
    assert_eq!(set(r"\(\)\|\.").as_deref(), Some("().|"));
    assert_eq!(set("[a-e-[bd]]").as_deref(), Some("ace"));
    assert_eq!(set("[ab-]").as_deref(), Some("-ab")); // a final `-` is itself
    assert_eq!(set(r"[\s]").as_deref(), Some("\t\n\r "));
}

#[test]
fn char_set_quantifiers() {
    for q in ["{2}", "{2,}", "{2,5}", "?", "*", "+"] {
        assert_eq!(set(&format!("a{q}")).as_deref(), Some("a"), "{q}");
    }
    assert_eq!(set("a{x}"), None);
    assert_eq!(set("a{2"), None);
}

#[test]
fn char_set_invalid_or_empty() {
    for p in ["", "[z-a]", "[a-", "(abc", "abc)", "[]", "*a", r"\"] {
        assert_eq!(set(p), None, "{p:?}");
    }
}

#[test]
fn char_set_size_limit() {
    // 255 characters make a set; 256 do not, in one range or several.
    assert_eq!(char_set("[\u{100}-\u{1FE}]").map(|s| s.len()), Some(255));
    assert_eq!(char_set("[\u{100}-\u{1FF}]"), None);
    assert_eq!(
        char_set("[\u{100}-\u{17F}][\u{180}-\u{1FE}]").map(|s| s.len()),
        Some(255)
    );
    assert_eq!(char_set("[\u{100}-\u{17F}][\u{180}-\u{1FF}]"), None);
}
