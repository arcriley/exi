//! XML text to a tree, to schema-less EXI in each coding, and back: the
//! elements, attributes and text survive.
#![no_main]

use exi::dom::Document;
use exi::grammar::GrammarSet;
use exi::strings::{GlobalConfig, GlobalStrings};
use exi::{Coding, ErrorKind, OwnedEvent, Options, Reader, ReaderConfig, Writer, WriterConfig};
use libfuzzer_sys::fuzz_target;

/// What schema-less EXI with default options keeps, as text:
/// elements and attributes by namespace and local name (prefixes are
/// not kept), attributes in sorted order, and text, quoted.
fn essence(events: Vec<OwnedEvent>) -> Vec<String> {
    let mut buf = vec![0u8; 1 << 16];
    let mut out = Vec::new();
    for e in events {
        match e {
            OwnedEvent::StartElement(n) => {
                let n = n.as_name();
                out.push(format!("<{{{}}}{}", n.uri(), n.local_name()));
            }
            OwnedEvent::EndElement(_) => out.push(">".into()),
            OwnedEvent::Attribute(n, v) => {
                let n = n.as_name();
                let mut v = v.as_value().write_lexical(&mut buf).unwrap().to_string();
                // xsi:type is a QName: its prefix and surrounding
                // whitespace are not kept either.
                if n.is("http://www.w3.org/2001/XMLSchema-instance", "type") {
                    v = v.trim().rsplit(':').next().unwrap_or_default().to_string();
                }
                out.push(format!("@{{{}}}{}={v}", n.uri(), n.local_name()));
            }
            // Text either side of a comment or PI is one text node
            // once they are dropped.
            OwnedEvent::Characters(v) => {
                let t = v.as_value().write_lexical(&mut buf).unwrap();
                match out.last_mut() {
                    Some(last) if last.starts_with('"') => {
                        last.pop();
                        last.push_str(t);
                        last.push('"');
                    }
                    _ => out.push(format!("\"{t}\"")),
                }
            }
            _ => {}
        }
    }
    // Attribute order is not content: the writer may put xsi:type and
    // xsi:nil first.
    let mut i = 0;
    while i < out.len() {
        let n = out[i..].iter().take_while(|s| s.starts_with('@')).count();
        out[i..i + n].sort();
        i += n.max(1);
    }
    out
}

fuzz_target!(|data: &[u8]| {
    let Some((&flags, xml)) = data.split_first() else { return };
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let Ok(doc) = Document::parse_xml(&strings, xml) else { return };
    let set = GrammarSet::schemaless();
    let g = set.attach(&strings).unwrap();
    let coding = match flags % 4 {
        0 => Coding::ByteAligned,
        1 => Coding::BitPacked,
        2 => Coding::PreCompression,
        _ => Coding::Compression,
    };
    let opts = Options::builder().coding(coding).build().unwrap();
    let mut w = Writer::new(Vec::new(), WriterConfig::new(opts.clone(), &g)).unwrap();
    // An xsi:type whose prefix is not declared cannot be written as a
    // QName.
    match doc.write(&mut w) {
        Err(e) if e.kind() == ErrorKind::Unencodable => return,
        r => r.unwrap(),
    }
    let exi = w.into_sink();
    let mut r: Reader = Reader::new(ReaderConfig::new(&g).options(opts)).unwrap();
    let mut back: Vec<OwnedEvent> = Vec::new();
    r.decode_all(&exi, &mut back).unwrap();
    let mut original: Vec<OwnedEvent> = Vec::new();
    doc.write(&mut original).unwrap();
    assert!(essence(original) == essence(back), "content changed");
});
