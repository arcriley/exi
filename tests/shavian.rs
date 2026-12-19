//! Shavian (U+10450 to U+1047F): every letter is four octets of UTF-8,
//! outside the BMP, where many XML parsers fail. Names and text in it
//! read the same whole and in pieces that cut its letters apart, as
//! XML text and in every EXI coding.
#![cfg(feature = "xml")]

use exi::grammar::{GrammarSet, Grammars};
use exi::strings::{GlobalConfig, GlobalStrings};
use exi::xml::{XmlConfig, XmlReader};
use exi::{
    Coding, EventSink, Options, OwnedEvent, OwnedValue, Reader, ReaderConfig,
    Step, Writer, WriterConfig,
};

/// The 48 letters of the Shavian alphabet.
fn letters() -> String {
    (0x10450..=0x1047f).map(|c| char::from_u32(c).unwrap()).collect()
}

/// An element named 𐑖𐑱𐑝𐑾𐑯 with an attribute 𐑤𐑧𐑑𐑼 and `n` letters
/// of text, as XML text.
fn document(n: usize) -> String {
    let text: String = letters().chars().cycle().take(n).collect();
    format!("<𐑖𐑱𐑝𐑾𐑯 𐑤𐑧𐑑𐑼=\"𐑩𐑤𐑓𐑩𐑚𐑧𐑑\">{text}<𐑢𐑻𐑛/></𐑖𐑱𐑝𐑾𐑯>")
}

fn read_xml(g: &Grammars<'_>, xml: &[u8], piece: usize) -> Vec<OwnedEvent> {
    let mut r = XmlReader::<64>::new(XmlConfig::new(), g);
    let mut rest = xml;
    let mut out = Vec::new();
    loop {
        let n = r.feed(&rest[..rest.len().min(piece)]);
        rest = &rest[n..];
        if rest.is_empty() {
            r.end_input();
        }
        loop {
            match r.next().unwrap() {
                Step::Event(e, _) => out.push(e.to_owned()),
                Step::NeedInput => break,
                Step::End => return out,
            }
        }
    }
}

fn read_exi(g: &Grammars<'_>, exi: &[u8], piece: usize) -> Vec<OwnedEvent> {
    let mut r = Reader::<64>::new(ReaderConfig::new(g)).unwrap();
    let mut rest = exi;
    let mut out = Vec::new();
    loop {
        let n = r.feed(&rest[..rest.len().min(piece)]);
        rest = &rest[n..];
        if rest.is_empty() {
            r.end_input();
        }
        loop {
            match r.next().unwrap() {
                Step::Event(e, _) => out.push(e.to_owned()),
                Step::NeedInput => break,
                Step::End => return out,
            }
        }
    }
}

fn write_exi(
    g: &Grammars<'_>,
    events: &[OwnedEvent],
    coding: Coding,
) -> Vec<u8> {
    let options = Options::builder().coding(coding).build().unwrap();
    let mut w =
        Writer::new(Vec::new(), WriterConfig::new(options, g)).unwrap();
    for e in events {
        w.event(&e.as_event()).unwrap();
    }
    w.into_sink()
}

fn codings() -> Vec<Coding> {
    let mut c = vec![Coding::ByteAligned];
    if cfg!(feature = "bit-packed") {
        c.push(Coding::BitPacked);
    }
    if cfg!(feature = "compression") {
        c.extend([Coding::PreCompression, Coding::Compression]);
    }
    c
}

#[test]
fn shavian_reads_the_same_in_any_pieces() {
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let set = GrammarSet::schemaless();
    let g = set.attach(&strings).unwrap();
    let xml = document(200);
    let whole = read_xml(&g, xml.as_bytes(), xml.len());
    let text: String = letters().chars().cycle().take(200).collect();
    assert!(
        whole.contains(&OwnedEvent::Characters(OwnedValue::Str(text.into()))),
        "{whole:?}"
    );
    // Pieces of 1 to 3 octets cut every letter; 5 and 7 cut them at
    // every offset.
    for piece in [1, 2, 3, 5, 7] {
        assert_eq!(
            read_xml(&g, xml.as_bytes(), piece),
            whole,
            "XML in {piece}"
        );
    }
    for coding in codings() {
        let exi = write_exi(&g, &whole, coding);
        for piece in [1, 2, 3, 5, 7, exi.len()] {
            assert_eq!(
                read_exi(&g, &exi, piece),
                whole,
                "{coding:?} in pieces of {piece}"
            );
        }
    }
}

/// C strings end at the first NUL, also inside a letter and within a
/// length given with them: a letter it cuts is refused.
#[cfg(feature = "capi")]
#[test]
fn c_strings_end_at_nul() {
    use core::ptr::{null, null_mut};
    use exi::capi::dom::*;
    unsafe {
        let d = exiNewDoc(c"1.0".as_ptr().cast());
        let e = exiNewDocNode(d, null_mut(), c"e".as_ptr().cast(), null());
        exiDocSetRootElement(d, e);
        let xml = |n: exiNodePtr| {
            let (mut mem, mut size) = (null_mut(), 0);
            exiNodeDumpMemory(n, &mut mem, &mut size);
            if mem.is_null() {
                return "no XML".to_string();
            }
            let s = String::from_utf8(
                std::slice::from_raw_parts(mem, size as usize).to_vec(),
            );
            exiFree(mem.cast());
            s.unwrap()
        };
        let whole = "𐑖\0𐑱\0".as_bytes();
        let cut = b"\xf0\x90\x91\x00\x96\x00"; // 𐑖 cut after 3 octets

        exiAddChild(e, exiNewDocText(d, whole.as_ptr()));
        assert_eq!(xml(e), "<e>𐑖</e>");
        assert!(exiNewDocText(d, cut.as_ptr()).is_null());
        exiNodeSetContent(e, null());
        exiAddChild(e, exiNewDocTextLen(d, whole.as_ptr(), 9));
        assert_eq!(xml(e), "<e>𐑖</e>");
        assert!(exiNewDocTextLen(d, cut.as_ptr(), 5).is_null());

        assert_eq!(exiNodeSetContentLen(e, whole.as_ptr(), 9), 0);
        assert_eq!(xml(e), "<e>𐑖</e>");
        assert_eq!(exiNodeSetContentLen(e, cut.as_ptr(), 5), -1);
        assert_eq!(exiNodeSetContent(e, cut.as_ptr()), -1);
        assert_eq!(exiNodeAddContentLen(e, cut.as_ptr(), 5), -1);
        assert_eq!(xml(e), "<e>𐑖</e>", "unchanged");
        assert_eq!(exiNodeSetContent(e, null()), 0, "NULL: no content");

        // XML text ends at its NUL too, and cannot hold one.
        let text = "<a>𐑖</a>\0<b/>\0".as_bytes();
        let p = exiParseDoc(text.as_ptr());
        assert_eq!(xml(exiDocGetRootElement(p)), "<a>𐑖</a>");
        exiFreeDoc(p);
        let size = (text.len() - 1) as core::ffi::c_int;
        assert!(
            exiReadMemory(text.as_ptr().cast(), size, null(), null(), 0)
                .is_null()
        );
        exiFreeDoc(d);
    }
}

/// Arc's test string: Shavian letters around an ASCII space.
const PHRASE: &str = "𐑓𐑳𐑒 𐑿";

/// The phrase as text and as an attribute value, read whole and in
/// pieces of every size, as XML text and in every EXI coding.
#[test]
fn the_phrase_reads_the_same_in_any_pieces() {
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let set = GrammarSet::schemaless();
    let g = set.attach(&strings).unwrap();
    let xml = format!("<p a=\"{PHRASE}\">{PHRASE}</p>");
    let whole = read_xml(&g, xml.as_bytes(), xml.len());
    assert!(
        whole
            .contains(&OwnedEvent::Characters(OwnedValue::Str(PHRASE.into()))),
        "{whole:?}"
    );
    for piece in 1..xml.len() {
        assert_eq!(
            read_xml(&g, xml.as_bytes(), piece),
            whole,
            "XML in {piece}"
        );
    }
    for coding in codings() {
        let exi = write_exi(&g, &whole, coding);
        for piece in 1..=exi.len() {
            assert_eq!(
                read_exi(&g, &exi, piece),
                whole,
                "{coding:?} in {piece}"
            );
        }
    }
}

/// A NUL at every offset of the phrase ends it there: the text is what
/// comes before, or the call is refused when that cuts a letter.
/// Nothing after the NUL is ever read.
#[cfg(feature = "capi")]
#[test]
fn the_phrase_ends_at_a_nul_anywhere() {
    use core::ptr::null_mut;
    use exi::capi::dom::*;
    use std::ffi::CStr;
    let p = PHRASE.as_bytes();
    unsafe {
        let d = exiNewDoc(c"1.0".as_ptr().cast());
        for at in 0..=p.len() {
            let mut s = p[..at].to_vec();
            s.push(0);
            s.extend_from_slice(&p[at..]);
            s.push(0);
            let before = std::str::from_utf8(&p[..at]).ok();
            for len in [false, true] {
                let t = if len {
                    exiNewDocTextLen(d, s.as_ptr(), (s.len() - 1) as _)
                } else {
                    exiNewDocText(d, s.as_ptr())
                };
                match before {
                    None => assert!(t.is_null(), "NUL at {at} cuts a letter"),
                    Some(b) => {
                        assert!(!t.is_null(), "NUL at {at}");
                        let c = exiNodeGetContent(t);
                        assert_eq!(
                            CStr::from_ptr(c.cast()).to_bytes(),
                            b.as_bytes()
                        );
                        exiFree(c.cast());
                        exiFreeNode(t);
                    }
                }
            }
            let e =
                exiNewDocNode(d, null_mut(), c"e".as_ptr().cast(), s.as_ptr());
            assert_eq!(
                e.is_null(),
                before.is_none(),
                "element content, NUL at {at}"
            );
            exiFreeNode(e);
        }
        exiFreeDoc(d);
    }
}

/// A string that may be NULL is refused when it is not UTF-8, not
/// taken as NULL: content is not dropped, and a prefix does not become
/// the default namespace.
#[cfg(feature = "capi")]
#[test]
fn a_cut_letter_is_not_null() {
    use core::ptr::null_mut;
    use exi::capi::dom::*;
    let cut = b"\xf0\x90\x91\x00";
    unsafe {
        let d = exiParseDoc(c"<r xmlns='urn:d'/>".as_ptr().cast());
        let r = exiDocGetRootElement(d);
        let e = c"e".as_ptr().cast();
        assert!(exiNewDocNode(d, null_mut(), e, cut.as_ptr()).is_null());
        assert!(exiNewChild(r, null_mut(), e, cut.as_ptr()).is_null());
        assert!(exiNewDocPI(d, e, cut.as_ptr()).is_null());
        assert!(exiNewProp(r, e, cut.as_ptr()).is_null());
        assert!(exiNewNs(r, c"urn:x".as_ptr().cast(), cut.as_ptr()).is_null());
        assert!(exiSearchNs(d, r, cut.as_ptr()).is_null());
        assert!((*r).children.is_null() && (*r).properties.is_null());
        exiFreeDoc(d);
    }
}
