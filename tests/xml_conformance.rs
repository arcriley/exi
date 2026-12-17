//! XML token boundaries, character normalization and encoding
//! detection.
#![cfg(feature = "xml")]

use exi::grammar::GrammarSet;
use exi::strings::{GlobalConfig, GlobalStrings};
use exi::xml::{XmlConfig, XmlReader};
use exi::{ErrorKind, OwnedEvent, OwnedValue, Step};

include!("support/cases.rs");

fn events(input: &[u8], chunk: usize) -> exi::Result<Vec<OwnedEvent>> {
    let strings = GlobalStrings::new(GlobalConfig::new())?;
    let grammar = GrammarSet::schemaless();
    let grammars = grammar.attach(&strings)?;
    let cfg = XmlConfig::new()
        .report_pis(true)
        .report_comments(true)
        .report_doctype(true);
    let mut reader = XmlReader::<4096>::new(cfg, &grammars);
    let mut events = Vec::new();
    let mut rest = input;
    loop {
        let count = reader.feed(&rest[..rest.len().min(chunk)]);
        rest = &rest[count..];
        if rest.is_empty() {
            reader.end_input();
        }
        loop {
            match reader.next()? {
                Step::Event(e, _) => events.push(e.to_owned()),
                Step::End => return Ok(events),
                Step::NeedInput => {
                    assert!(count > 0 && !rest.is_empty(), "reader stalled");
                    break;
                }
            }
        }
    }
}

#[test]
fn learned_attributes_follow_namespace_bindings() {
    let xml = br#"<r xmlns:p="a"><line p:qty="1" sku="2"/>
        <line sku="3" p:qty="4" xmlns:p="b"/><line p:qty="5"/></r>"#;
    let parsed = events(xml, 1).unwrap();
    let uris: Vec<_> = parsed
        .iter()
        .filter_map(|e| match e {
            OwnedEvent::Attribute(n, _)
                if n.as_name().local_name() == "qty" =>
            {
                Some(n.as_name().uri().to_string())
            }
            _ => None,
        })
        .collect();
    assert_eq!(uris, ["a", "b", "a"]);

    let mut xml = String::from("<line sku='0'");
    for i in 0..70 {
        xml.push_str(&format!(" a{i}='1'"));
    }
    assert!(events(format!("{xml}/>").as_bytes(), 7).is_ok());
    assert!(events(format!("{xml} sku='2'/>").as_bytes(), 7).is_err());
}

// Put the cut between left and right at the specified offset in the
// input.
fn split(left: &str, right: &str, boundary: usize) {
    let xml = format!("{left}{right}");
    let expected = events(xml.as_bytes(), 4096).unwrap();
    let padded = format!("{}{xml}", " ".repeat(boundary - left.len()));
    assert_eq!(events(padded.as_bytes(), boundary).unwrap(), expected);
}

macro_rules! splits {
    ($name:ident, $left:expr, $right:expr) => {
        mod $name {
            use super::*;
            cases!(split;
                before_ring($left, $right, 4094), last_byte($left, $right, 4095),
                at_wrap($left, $right, 4096), after_wrap($left, $right, 4097),
            );
        }
    };
}

splits!(element_name, "<name", "space/>");
splits!(attribute_name, "<r num", "ber='42'/>");
splits!(attribute_value, "<r n='one", " two'/>");
splits!(named_reference, "<r>&am", "p;</r>");
splits!(character_reference, "<r>&#x1F", "600;</r>");
splits!(end_cdata, "<r><![CDATA[a]]", "></r>");
splits!(end_comment, "<r><!--ok-", "-></r>");
splits!(end_pi, "<r><?p data?", "></r>");
splits!(line_end, "<r>one\r", "\ntwo</r>");

fn split_codepoint(c: char, boundary: usize) {
    let xml = format!("<r>{c}</r>");
    let expected = events(xml.as_bytes(), 4096).unwrap();
    for inside in 1..c.len_utf8() {
        let padded = format!("{}{xml}", " ".repeat(boundary - 3 - inside));
        assert_eq!(events(padded.as_bytes(), boundary).unwrap(), expected);
    }
}

macro_rules! utf8_splits {
    ($name:ident, $ch:expr) => {
        mod $name {
            use super::*;
            cases!(split_codepoint;
                before_ring($ch, 4094), last_byte($ch, 4095),
                at_wrap($ch, 4096), after_wrap($ch, 4097),
            );
        }
    };
}
utf8_splits!(two_bytes, 'é');
utf8_splits!(three_bytes, '界');
utf8_splits!(four_bytes, '😀');

fn rejects(xml: &str) {
    for chunk in [1, 3, 4096] {
        assert_eq!(
            events(xml.as_bytes(), chunk).unwrap_err().kind(),
            ErrorKind::Xml
        );
    }
}
cases!(rejects;
    wrong_end("<a></b>"), second_root("<a/><b/>"),
    preceding_text("outside<a/>"), following_text("<a/>outside"),
    repeated_attr("<a n='1' n='2'/>"),
    repeated_ns("<a xmlns:p='u' xmlns:p='v'/>"),
    empty_ns_prefix("<a xmlns:='u'/>"),
    expanded_attr("<a xmlns:p='u' xmlns:q='u' p:n='1' q:n='2'/>"),
    attr_markup("<a n='<'/>"), text_cdata_close("<a>]]></a>"),
    comment_dash("<a><!--a--b--></a>"), misplaced_decl(" <?xml version='1.0'?><a/>"),
    undefined_entity("<a>&unknown;</a>"), null_reference("<a>&#0;</a>"),
    surrogate_reference("<a>&#xD800;</a>"), out_of_range_reference("<a>&#x110000;</a>"),
    unbound_element("<p:a/>"), unbound_attr("<a p:n='1'/>"),
    rebind_xml("<r xmlns:xml='u'/>"), rebind_xmlns("<r xmlns:xmlns='u'/>"),
    reserved_uri("<r xmlns:p='http://www.w3.org/2000/xmlns/'/>"),
    null_char("<a>\0</a>"), backspace("<a>\x08</a>"), vertical_tab("<a>\x0b</a>"),
    form_feed("<a>\x0c</a>"), shift_out("<a>\x0e</a>"), unit_separator("<a>\x1f</a>"),
    noncharacter_fffe("<a>\u{fffe}</a>"), noncharacter_ffff("<a>\u{ffff}</a>"),
);

fn normalized(xml: &str, expected: OwnedEvent) {
    for chunk in [1, 3, 4096] {
        let parsed = events(xml.as_bytes(), chunk).unwrap();
        assert!(parsed.contains(&expected), "{parsed:?}");
    }
}
cases!(normalized;
    text_cr("<r>a\rb</r>", OwnedEvent::Characters(OwnedValue::Str("a\nb".into()))),
    cdata_crlf("<r><![CDATA[a\r\nb]]></r>", OwnedEvent::Characters(OwnedValue::Str("a\nb".into()))),
    comment_cr("<!--a\rb--><r/>", OwnedEvent::Comment("a\nb".into())),
    pi_crlf("<r/><?p a\r\nb?>", OwnedEvent::ProcessingInstruction {target: "p".into(), data:"a\nb".into()}),
    attribute_space("<r a='\t\r\n\r'/>", OwnedEvent::Attribute(exi::OwnedName::new("","a"), OwnedValue::Str("   ".into()))),
    reference_space("<r a='&#9;&#10;&#13;'/>", OwnedEvent::Attribute(exi::OwnedName::new("","a"), OwnedValue::Str("\t\n\r".into()))),
);

fn utf16(little: bool, suffix: &[u16], valid: bool) {
    let mut bytes = Vec::new();
    for unit in [0xfeff]
        .into_iter()
        .chain("<r>".encode_utf16())
        .chain(suffix.iter().copied())
        .chain("</r>".encode_utf16())
    {
        bytes.extend(if little {
            unit.to_le_bytes()
        } else {
            unit.to_be_bytes()
        });
    }
    for chunk in [1, 2, 3, 4096] {
        let parsed = events(&bytes, chunk);
        if valid {
            assert_eq!(
                parsed.unwrap(),
                events(b"<r>&#x1F600;</r>", 4096).unwrap()
            );
        } else {
            assert_eq!(parsed.unwrap_err().kind(), ErrorKind::Xml);
        }
    }
}
cases!(utf16;
    little_pair(true, &[0xd83d,0xde00], true), big_pair(false, &[0xd83d,0xde00], true),
    little_lone_high(true, &[0xd83d], false), big_lone_high(false, &[0xd83d], false),
    little_lone_low(true, &[0xde00], false), big_lone_low(false, &[0xde00], false),
    little_double_high(true, &[0xd83d,0xd83d], false), big_double_high(false, &[0xd83d,0xd83d], false),
);

#[test]
fn quoted_tags_and_unicode_text_across_refills() {
    let value = "界>'".repeat(1500);
    let xml =
        format!("<root><a x=\"{value}\" y='&quot;>'>é]]]界]>β</a></root>");
    let expected = events(xml.as_bytes(), 4096).unwrap();
    assert!(expected.contains(&OwnedEvent::Attribute(
        exi::OwnedName::new("", "x"),
        OwnedValue::Str(value.into()),
    )));
    assert!(expected.contains(&OwnedEvent::Characters(OwnedValue::Str(
        "é]]]界]>β".into()
    ),)));
    for chunk in [1, 2, 7, 16, 63, 4095] {
        assert_eq!(events(xml.as_bytes(), chunk).unwrap(), expected);
    }
}

#[test]
fn element_visitor_routes_stream_children() {
    let bytes = br#"<!DOCTYPE stream [<!ATTLIST p:message version CDATA "v1">]><stream><p:message to="a&amp;b" xmlns:p="urn:c"><nested><p:message/></nested></p:message><iq/></stream>"#;
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let set = GrammarSet::schemaless();
    let g = set.attach(&strings).unwrap();
    for chunk in [1, 7, 64] {
        let mut r = XmlReader::<64>::new(XmlConfig::new(), &g);
        let mut seen = Vec::new();
        for part in bytes.chunks(chunk) {
            assert_eq!(r.feed(part), part.len());
            let status = r
                .visit_elements(2, |name, tag| {
                    seen.push((
                        name.uri().to_string(),
                        name.local_name().to_string(),
                        tag.is_some(),
                    ));
                    if let Some(t) = tag {
                        if name.is("urn:c", "message") {
                            assert_eq!(
                                t.namespaces().next().unwrap().prefix,
                                "p"
                            );
                            let attrs: Vec<_> = t
                                .attributes()
                                .map(|(n, v)| (n.local_name(), v))
                                .collect();
                            assert_eq!(
                                attrs,
                                [("to", "a&b"), ("version", "v1")]
                            );
                        } else {
                            assert_eq!(t.attributes().count(), 0);
                        }
                    }
                    Ok(())
                })
                .unwrap();
            assert_eq!(status, exi::Status::NeedInput);
        }
        r.end_input();
        assert_eq!(
            r.visit_elements(2, |_, _| panic!()).unwrap(),
            exi::Status::End
        );
        assert_eq!(
            seen,
            [
                ("urn:c".into(), "message".into(), true),
                ("urn:c".into(), "message".into(), false),
                ("".into(), "iq".into(), true),
                ("".into(), "iq".into(), false)
            ]
        );
    }
}

#[test]
fn whole_document_visits_borrow_values_and_keep_validating() {
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let set = GrammarSet::schemaless();
    let g = set.attach(&strings).unwrap();
    let xml = b"<stream><message to='juliet'/><iq><bad></iq></stream>";
    let mut boundaries = 0;
    let err = XmlReader::<64>::visit_document(XmlConfig::new(), &g, xml, 2, |name, tag| {
        boundaries += 1;
        if name.is("", "message") {
            if let Some(t) = tag {
                let (_, to) = t.attributes().next().unwrap();
                assert_eq!(to, "juliet");
                assert_eq!(to.as_ptr(), xml[21..].as_ptr());
            }
        }
        Ok(())
    }).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Xml);
    assert_eq!(boundaries, 3);
}

#[test]
fn whole_document_visits_utf16() {
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let set = GrammarSet::schemaless();
    let g = set.attach(&strings).unwrap();
    let mut xml = vec![0xff, 0xfe];
    for unit in "<r a='é\r\n界'/>".encode_utf16() {
        xml.extend(unit.to_le_bytes());
    }
    let mut n = 0;
    XmlReader::<64>::visit_document(XmlConfig::new(), &g, &xml, 1, |_, tag| {
        if let Some(t) = tag {
            assert_eq!(t.attributes().next().unwrap().1, "é 界");
        }
        n += 1;
        Ok(())
    }).unwrap();
    assert_eq!(n, 2);
}

#[test]
fn visit_and_next_agree_across_refills() -> exi::Result<()> {
    let xml = br#"<!DOCTYPE r [
        <!ENTITY e "<p:c p:x='&amp;' xmlns:p='urn:c'/>">
        <!ATTLIST p:c n NMTOKENS " one  two ">
    ]><r a="1" xmlns="urn:r">before&e;after<!--c--><?pi d?><p:c xmlns:p="urn:c"/></r>"#;
    let strings = GlobalStrings::new(GlobalConfig::new())?;
    let set = GrammarSet::schemaless();
    let g = set.attach(&strings)?;
    let cfg = XmlConfig::new().report_doctype(true);
    for chunk in [1, 7, 64] {
        let mut pull = XmlReader::<64>::new(cfg.clone(), &g);
        let mut push = XmlReader::<64>::new(cfg.clone(), &g);
        let mut expected = Vec::new();
        let mut seen = Vec::new();
        for part in xml.chunks(chunk).chain([&[][..]]) {
            assert_eq!(pull.feed(part), part.len());
            assert_eq!(push.feed(part), part.len());
            if part.is_empty() {
                pull.end_input();
                push.end_input();
            }
            let stop = loop {
                match pull.next()? {
                    Step::Event(ev, meta) => {
                        expected.push((ev.to_owned(), meta))
                    }
                    Step::NeedInput => break exi::Status::NeedInput,
                    Step::End => break exi::Status::End,
                }
            };
            let status = push.visit(|ev, meta| {
                seen.push((ev.to_owned(), *meta));
                Ok(())
            })?;
            assert_eq!(status, stop);
            assert_eq!(seen, expected);
            assert_eq!(pull.position(), push.position());
        }
        assert_eq!(seen.iter().filter(|(e, _)| matches!(e,
            OwnedEvent::Attribute(n, OwnedValue::Str(v)) if n.as_name().is("", "n") && v.as_ref() == "one two"
        )).count(), 2);
    }
    Ok(())
}

#[test]
fn resume_visit_after_pulling_part_of_an_empty_tag() -> exi::Result<()> {
    let xml = br#"<p:r a="1" p:b="2" xmlns:p="urn:r"/>"#;
    let expected = events(xml, 64)?;
    let strings = GlobalStrings::new(GlobalConfig::new())?;
    let set = GrammarSet::schemaless();
    let g = set.attach(&strings)?;
    for cut in 0..=expected.len() {
        let mut reader = XmlReader::<64>::new(XmlConfig::new(), &g);
        reader.feed(xml);
        reader.end_input();
        let mut got = Vec::new();
        for _ in 0..cut {
            let Step::Event(ev, _) = reader.next()? else { panic!() };
            got.push(ev.to_owned());
        }
        let status = reader.visit(|ev, _| {
            got.push(ev.to_owned());
            Ok(())
        })?;
        assert_eq!(status, exi::Status::End);
        assert_eq!(got, expected);
    }
    Ok(())
}

#[test]
fn visit_stops_at_callback_error() -> exi::Result<()> {
    let strings = GlobalStrings::new(GlobalConfig::new())?;
    let set = GrammarSet::schemaless();
    let g = set.attach(&strings)?;
    let mut reader = XmlReader::<64>::new(XmlConfig::new(), &g);
    reader.feed(b"<r a='1' b='2'/>");
    reader.end_input();
    let error = reader
        .visit(|event, _| {
            if let exi::Event::Attribute(..) = event {
                return Err(exi::Error::new(ErrorKind::Arg, "stop"));
            }
            Ok(())
        })
        .unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Arg);
    assert_eq!(reader.next().unwrap_err().kind(), ErrorKind::State);
    Ok(())
}

#[test]
fn tag_positions_and_line_ends() -> exi::Result<()> {
    let strings = GlobalStrings::new(GlobalConfig::new())?;
    let set = GrammarSet::schemaless();
    let g = set.attach(&strings)?;
    let mut reader = XmlReader::<64>::new(XmlConfig::new(), &g);
    let xml = "<r>abc界é\r\n猫<p:t a='x' xmlns:p='u'/></r>";
    reader.feed(xml.as_bytes());
    reader.end_input();
    let mut seen = Vec::new();
    reader.visit(|_, meta| {
        let p = meta.position;
        seen.push((meta.depth, p.line, p.column, p.event));
        Ok(())
    })?;
    assert_eq!(
        &seen[3..7],
        &[(2, 2, 2, 3), (2, 2, 2, 3), (2, 2, 2, 3), (1, 2, 2, 3)]
    );
    assert_eq!(seen[7], (0, 2, 26, 7));
    Ok(())
}

/// Comments, PIs, CDATA sections and a DOCTYPE read a byte or a few at a
/// time give the events they give read whole. Their end is searched for
/// from where the last search stopped (found by fuzzing: it started over
/// for each piece, so one long PI took time quadratic in its length).
#[test]
fn split_markup_reads_as_whole() {
    let docs = [
        "<!DOCTYPE r [<!-- a > b ' \" - -->\n<?p x > y ?>\n<!ENTITY e 'v>w'>\n<!ATTLIST r a CDATA \"d]>\">]><r>&e;</r>",
        "<r><?pi a?b ?? > ?><!-- - -> - - --><![CDATA[ ] ]] ]>]]]></r>",
        "<?xml version='1.0'?><!--é--><r><!--ü--><?π ü?></r>",
        "<!DOCTYPE r SYSTEM 'a>b' [<!--x-->]><r/>",
        // A ] before markup is not the start of a ]]> after it.
        "<r>]<v>]></v>]<!--c-->]>]]<?p?>></r>",
    ];
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let set = GrammarSet::schemaless();
    let g = set.attach(&strings).unwrap();
    let cfg = || {
        XmlConfig::new()
            .report_comments(true)
            .report_pis(true)
            .report_doctype(true)
    };
    for doc in docs {
        let read = |piece: usize| {
            let mut r = XmlReader::<64>::new(cfg(), &g);
            let mut rest = doc.as_bytes();
            let mut out = Vec::new();
            loop {
                let n = r.feed(&rest[..rest.len().min(piece)]);
                rest = &rest[n..];
                if rest.is_empty() {
                    r.end_input();
                }
                loop {
                    match r.next().unwrap_or_else(|e| panic!("{doc} in {piece}: {e}")) {
                        Step::Event(e, _) => out.push(e.to_owned()),
                        Step::NeedInput => break,
                        Step::End => return out,
                    }
                }
            }
        };
        let whole: Vec<OwnedEvent> = read(doc.len());
        assert!(whole.len() > 3, "{doc}: {whole:?}");
        for piece in 1..10 {
            assert_eq!(read(piece), whole, "{doc} in pieces of {piece}");
        }
    }
}
