//! Whole and split byte streams across all supported body codings.

use exi::grammar::{GrammarSet, Grammars};
use exi::strings::{GlobalConfig, GlobalStrings};
use exi::{
    Coding, ErrorKind, EventSink, Header, Options, OwnedEvent, Reader,
    ReaderConfig, Step, Writer, WriterConfig,
};

include!("support/cases.rs");

fn decode(
    g: &Grammars<'_>,
    options: &Options,
    mut bytes: &[u8],
    chunk: usize,
) -> exi::Result<Vec<OwnedEvent>> {
    let mut reader =
        Reader::<64>::new(ReaderConfig::new(g).options(options.clone()))?;
    let mut events = Vec::new();
    loop {
        let fed = reader.feed(&bytes[..bytes.len().min(chunk)]);
        bytes = &bytes[fed..];
        if bytes.is_empty() {
            reader.end_input();
        }
        loop {
            match reader.next()? {
                Step::Event(event, _) => events.push(event.to_owned()),
                Step::End => return Ok(events),
                Step::NeedInput => {
                    assert!(fed > 0 && !bytes.is_empty());
                    break;
                }
            }
        }
    }
}

fn split_document(coding: Coding, depth: usize, attributes: usize) {
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let set = GrammarSet::schemaless();
    let g = set.attach(&strings).unwrap();
    let options =
        Options::builder().coding(coding).block_size(3).build().unwrap();
    let mut writer = Writer::new(
        Vec::new(),
        WriterConfig::new(options.clone(), &g)
            .header(Header::Bare { cookie: true }),
    )
    .unwrap();
    for level in 0..depth {
        writer.start_element("node").unwrap();
        for i in 0..attributes {
            writer.attribute(format!("attribute{i}").as_str(), "é😀").unwrap();
        }
        if level + 1 == depth && depth > 1 {
            writer.text("value in the deepest element").unwrap();
        }
    }
    for _ in 0..depth {
        writer.end_element().unwrap();
    }
    writer.end_document().unwrap();
    let bytes = writer.into_sink();
    let expected = decode(&g, &options, &bytes, bytes.len()).unwrap();
    assert_eq!(
        expected
            .iter()
            .filter(|e| matches!(e, OwnedEvent::StartElement(_)))
            .count(),
        depth
    );
    assert_eq!(
        expected
            .iter()
            .filter(|e| matches!(e, OwnedEvent::Attribute(..)))
            .count(),
        depth * attributes
    );
    for chunk in [1, 2, 3, 11] {
        assert_eq!(decode(&g, &options, &bytes, chunk).unwrap(), expected);
    }
    for end in 0..bytes.len() {
        let error = decode(&g, &options, &bytes[..end], 3).unwrap_err();
        assert_eq!(
            error.kind(),
            ErrorKind::Truncated,
            "cut {end} of {}: {error}",
            bytes.len()
        );
    }
}

cases!(split_document;
    byte_empty_element(Coding::ByteAligned, 1, 0),
    byte_many_attributes(Coding::ByteAligned, 1, 16),
    byte_deep_tree(Coding::ByteAligned, 48, 0),
);
#[cfg(feature = "bit-packed")]
cases!(split_document;
    bit_empty_element(Coding::BitPacked, 1, 0),
    bit_many_attributes(Coding::BitPacked, 1, 16),
    bit_deep_tree(Coding::BitPacked, 48, 0),
);
#[cfg(feature = "compression")]
cases!(split_document;
    pre_empty_element(Coding::PreCompression, 1, 0),
    pre_many_attributes(Coding::PreCompression, 1, 16),
    pre_deep_tree(Coding::PreCompression, 48, 0),
    compressed_empty_element(Coding::Compression, 1, 0),
    compressed_many_attributes(Coding::Compression, 1, 16),
    compressed_deep_tree(Coding::Compression, 48, 0),
);

#[test]
fn split_names_and_values_across_blocks() -> exi::Result<()> {
    fn document(sink: &mut impl EventSink) -> exi::Result<()> {
        let root = exi::Name::local("root");
        let name = exi::Name::new("urn:test", "item").with_prefix("p");
        let attr = exi::Name::new("urn:test", "key").with_prefix("p");
        let text = "é".repeat(100); // larger than the input ring
        sink.start_document()?;
        sink.start_element(root)?;
        sink.namespace("p", "urn:test")?;
        for value in ["first", "second", "second"] {
            sink.start_element(name)?;
            sink.attribute(attr, value)?;
            sink.text(text.as_str())?;
            sink.event(&exi::Event::EndElement(name))?;
        }
        sink.event(&exi::Event::EndElement(root))?;
        sink.end_document()
    }

    let strings = GlobalStrings::new(GlobalConfig::new())?;
    let set = GrammarSet::schemaless();
    let g = set.attach(&strings)?;
    let mut expected = Vec::new();
    document(&mut expected)?;
    for coding in [
        Coding::ByteAligned,
        #[cfg(feature = "bit-packed")]
        Coding::BitPacked,
        #[cfg(feature = "compression")]
        Coding::PreCompression,
        #[cfg(feature = "compression")]
        Coding::Compression,
    ] {
        let options = Options::builder()
            .coding(coding)
            .preserve(exi::Preserve::PREFIXES)
            .block_size(2)
            .value_partition_capacity(Some(2))
            .build()?;
        let mut w = Writer::new(
            Vec::new(),
            WriterConfig::new(options.clone(), &g)
                .header(Header::Bare { cookie: false }),
        )?;
        document(&mut w)?;
        let bytes = w.into_sink();
        for chunk in [bytes.len(), 1] {
            let events = decode(&g, &options, &bytes, chunk)?;
            assert_eq!(events, expected, "{coding:?} in pieces of {chunk}");
        }
    }
    Ok(())
}

/// Bytes after a stream's document are ignored, even past a full input
/// buffer fed a byte at a time (found by fuzzing: the reader stopped
/// taking input and waited for it forever).
#[test]
fn bytes_after_the_document_are_ignored() -> exi::Result<()> {
    let strings = GlobalStrings::new(GlobalConfig::new())?;
    let set = GrammarSet::schemaless();
    let g = set.attach(&strings)?;
    let options = Options::builder().coding(Coding::ByteAligned).build()?;
    let mut stream = vec![0x80, 0x01, 0x02, b'a', 0x00];
    stream.extend_from_slice(&[0xb6; 200]);
    let events = decode(&g, &options, &stream, 1)?;
    assert_eq!(events.len(), 4, "{events:?}");
    Ok(())
}

/// The events of a stream, or the kind of error it ends with, read in
/// pieces of `chunk` bytes with the options in its header.
#[cfg(feature = "exig")]
fn outcome(
    g: &Grammars<'_>,
    mut bytes: &[u8],
    chunk: usize,
) -> Result<Vec<OwnedEvent>, ErrorKind> {
    let mut reader =
        Reader::<64>::new(ReaderConfig::new(g)).map_err(|e| e.kind())?;
    let mut events = Vec::new();
    loop {
        let fed = reader.feed(&bytes[..bytes.len().min(chunk)]);
        bytes = &bytes[fed..];
        if bytes.is_empty() {
            reader.end_input();
        }
        loop {
            match reader.next().map_err(|e| e.kind())? {
                Step::Event(event, _) => events.push(event.to_owned()),
                Step::End => return Ok(events),
                Step::NeedInput => break,
            }
        }
    }
}

/// A list of strings adds several values in one event. Split anywhere,
/// it reads as it does whole (found by fuzzing: a first item added
/// before a later one was cut off was added again on the retry).
#[cfg(feature = "exig")]
#[test]
fn split_string_lists_read_as_whole() -> exi::Result<()> {
    let strings = GlobalStrings::new(GlobalConfig::new())?;
    let set = GrammarSet::from_exig(include_bytes!(
        "../fixtures/input/complex.exig"
    ))?;
    let g = set.attach(&strings)?;
    // An xsi:type of xs:NMTOKENS, then a list of strings, in a stream
    // that ends early.
    let stream = [
        0xa0, 0x68, 0x7e, 0x02, 0x08, 0x04, 0x30, 0x00, 0x7e, 0x02, 0x08,
        0x04, 0x30, 0x00, 0x00, 0x14, 0x00, 0x14, 0x40, 0x00, 0x00, 0x00,
        0x3f, 0xe9, 0x2d, 0x00, 0x14, 0x40, 0x00, 0x3f, 0xe9, 0x2d,
    ];
    let whole = outcome(&g, &stream, stream.len());
    for chunk in 1..stream.len() {
        assert_eq!(outcome(&g, &stream, chunk), whole, "pieces of {chunk}");
    }
    Ok(())
}

/// A list of strings that repeats its own items: the later items are
/// hits on values the same event added. Split anywhere, it reads as it
/// does whole.
#[cfg(feature = "xsd")]
#[test]
fn split_lists_with_repeated_items_read_as_whole() -> exi::Result<()> {
    let strings = GlobalStrings::new(GlobalConfig::new())?;
    let set = GrammarSet::from_xsd(include_bytes!(
        "../fixtures/input/string-list.xsd"
    ))?;
    let g = set.attach(&strings)?;
    let mut codings = vec![Coding::ByteAligned];
    if cfg!(feature = "bit-packed") {
        codings.push(Coding::BitPacked);
    }
    for coding in codings {
        let options =
            Options::builder().coding(coding).strict(true).build()?;
        let mut w =
            Writer::new(Vec::new(), WriterConfig::new(options.clone(), &g))?;
        w.start_element(("urn:l", "root"))?;
        w.attribute("refs", "a b a")?;
        for text in ["a b a b c", "c a c"] {
            w.start_element(("urn:l", "tokens"))?;
            w.text(text)?;
            w.end_element()?;
        }
        w.start_element(("urn:l", "abc"))?;
        w.text("A B C")?;
        w.end_element()?;
        w.start_element(("urn:l", "word"))?;
        w.text("b")?;
        w.end_element()?;
        w.end_element()?;
        w.end_document()?;
        let bytes = w.into_sink();
        let whole = decode(&g, &options, &bytes, bytes.len())?;
        let text = format!("{whole:?}");
        assert!(text.contains(r#"Str("c"), Str("a"), Str("c")"#), "{text}");
        for chunk in 1..bytes.len() {
            assert_eq!(
                decode(&g, &options, &bytes, chunk)?,
                whole,
                "{coding:?} in pieces of {chunk}"
            );
        }
    }
    Ok(())
}
