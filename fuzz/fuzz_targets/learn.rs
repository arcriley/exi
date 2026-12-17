//! Schemas learned from a tree: the grammars built directly equal the
//! compiled XSD text, and they encode the tree in a strict stream that
//! decodes to the same elements, attributes and text.
#![no_main]

use exi::dom::Document;
use exi::dom::learn::{Fit, Learner};
use exi::strings::{GlobalConfig, GlobalStrings};
use exi::xsd::XsdCompiler;
use exi::{
    Coding, OwnedEvent, Options, Preserve, Reader, ReaderConfig, Writer, WriterConfig,
};
use libfuzzer_sys::fuzz_target;

const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";

/// What a strict stream keeps, as text: elements, attributes other
/// than `xsi:` sorted per element, and text that is not whitespace.
fn essence(events: Vec<OwnedEvent>) -> Vec<String> {
    let mut buf = vec![0u8; 1 << 16];
    let mut out = Vec::new();
    let mut attrs = Vec::new();
    for e in events {
        if !matches!(e, OwnedEvent::Attribute(..)) {
            attrs.sort();
            out.append(&mut attrs);
        }
        match e {
            OwnedEvent::StartElement(n) => {
                let n = n.as_name();
                out.push(format!("<{{{}}}{}", n.uri(), n.local_name()));
            }
            OwnedEvent::EndElement(_) => out.push(">".into()),
            OwnedEvent::Attribute(n, v) if n.as_name().uri() != XSI => {
                let n = n.as_name();
                let v = v.as_value().write_lexical(&mut buf).unwrap().to_string();
                attrs.push(format!("@{{{}}}{}={v}", n.uri(), n.local_name()));
            }
            OwnedEvent::Characters(v) => {
                let t = v.as_value().write_lexical(&mut buf).unwrap().to_string();
                if t.bytes().any(|b| !b" \t\r\n".contains(&b)) {
                    out.push(t);
                }
            }
            _ => {}
        }
    }
    out
}

fuzz_target!(|data: &[u8]| {
    let Some((&flags, xml)) = data.split_first() else { return };
    // A sequence of k optional elements makes an EXI grammar of about
    // k²/2 productions, so large inputs spend their time there.
    if xml.len() > 16 << 10 {
        return;
    }
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let Ok(doc) = Document::parse_xml(&strings, xml) else { return };
    let fit = if flags & 1 == 0 { Fit::General } else { Fit::Exact };
    let mut learn = Learner::new().fit(fit);
    learn.document(&doc).unwrap();
    let set = learn.grammars().unwrap();

    let docs = learn.schemas();
    let mut c = XsdCompiler::new();
    for d in &docs {
        c = c.document(&d.location, d.text.as_bytes());
    }
    let compiled = c.compile(&docs[0].location);
    if docs.len() == 1 {
        assert_eq!(set.digest().unwrap(), compiled.unwrap().digest().unwrap());
    }

    let g = set.attach(&strings).unwrap();
    // Lexical values, so typed values come back as written.
    let opts = Options::builder()
        .coding(Coding::ByteAligned)
        .strict(true)
        .preserve(Preserve::LEXICAL_VALUES)
        .build()
        .unwrap();
    let mut w = Writer::new(Vec::new(), WriterConfig::new(opts.clone(), &g)).unwrap();
    let mut original: Vec<OwnedEvent> = Vec::new();
    doc.write(&mut original).unwrap();
    // Strict streams cannot carry comments, PIs or a DTD. The learner
    // does not learn xsi:type, so a cast to a type outside the learned
    // one is refused. With lexical values the writer keeps
    // xsi:nil="false", which the learned schema does not allow on an
    // element that is not nillable. Both are open questions for Arc.
    // Other xsi: attributes, and an xsi:nil that is not a Boolean, fit
    // no schema.
    let plain = original.iter().all(|e| match e {
        OwnedEvent::Comment(_)
        | OwnedEvent::ProcessingInstruction { .. }
        | OwnedEvent::Doctype { .. } => false,
        OwnedEvent::Attribute(n, v) => {
            let n = n.as_name();
            n.uri() != XSI
                || n.is(XSI, "nil")
                    && v.as_value().as_str().is_some_and(|s| matches!(s.trim(), "true" | "1"))
        }
        _ => true,
    });
    if !plain {
        return;
    }
    doc.write(&mut w).unwrap();
    let exi = w.into_sink();
    let mut r: Reader = Reader::new(ReaderConfig::new(&g).options(opts)).unwrap();
    let mut back: Vec<OwnedEvent> = Vec::new();
    r.decode_all(&exi, &mut back).unwrap();
    assert!(essence(original) == essence(back), "content changed");
});
