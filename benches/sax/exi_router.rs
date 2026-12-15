// Route independent frames or a continuous input stream into
// per-destination queues. Every outgoing packet is an independent EXI
// document.
use super::{Timing, common, time_op};
use exi::grammar::{GrammarSet, Grammars};
use exi::infer::{Fit, SchemaInference};
use exi::strings::{GlobalConfig, GlobalStrings};
use exi::xml::{XmlConfig, XmlReader};
use exi::{
    Coding, Event, EventSink, EventSource, Header, Options, Reader,
    ReaderConfig, Step, Writer, WriterConfig,
};
use std::{borrow::Cow, collections::HashMap, fmt::Write, hint::black_box};

#[path = "grouped.rs"]
mod grouped;
use grouped::grouped_packet;

type Outbox<'a> = HashMap<String, Vec<Cow<'a, [u8]>>>;

fn writer<'g>(g: &'g Grammars<'g>, options: &Options) -> Writer<'g, Vec<u8>> {
    Writer::new(
        Vec::new(),
        WriterConfig::new(options.clone(), g)
            .header(Header::Bare { cookie: false }),
    )
    .unwrap()
}

// A compatible framed packet can be delivered once the routing address
// is known. Encoding an output packet requires reading through
// EndDocument.
fn route<R: EventSource>(
    reader: &mut R,
    mut refill: impl FnMut(&mut R),
    prefix_only: bool,
    mut output: Option<Writer<'_, Vec<u8>>>,
) -> (String, Option<Vec<u8>>) {
    let mut to = String::new();
    refill(reader);
    loop {
        match reader.next().unwrap() {
            Step::NeedInput => refill(reader),
            Step::End => break,
            Step::Event(event, meta) => {
                if let Some(w) = &mut output {
                    w.event(&event).unwrap();
                }
                match event {
                    Event::StartElement(n) if meta.depth == 1 => {
                        assert!(
                            n.uri() == "jabber:client"
                                && matches!(
                                    n.local_name(),
                                    "message" | "presence" | "iq"
                                )
                        );
                    }
                    Event::Attribute(n, v)
                        if meta.depth == 1 && n.is("", "to") =>
                    {
                        to.push_str(v.as_str().unwrap());
                        if prefix_only {
                            break;
                        }
                    }
                    Event::StartElement(_) | Event::EndElement(_)
                        if prefix_only =>
                    {
                        break;
                    }
                    _ => {}
                }
            }
        }
    }
    (to, output.map(Writer::into_sink))
}

fn xml_packet(
    g: &Grammars<'_>,
    mut xml: &[u8],
    opts: &Options,
) -> (String, Vec<u8>) {
    let mut r: XmlReader = XmlReader::new(XmlConfig::new(), g);
    let (to, bytes) = route(
        &mut r,
        |r| {
            xml = &xml[r.feed(xml)..];
            if xml.is_empty() {
                r.end_input();
            }
        },
        false,
        Some(writer(g, opts)),
    );
    (to, bytes.unwrap())
}

fn exi_packet<'a>(
    reader: &mut Reader<'_>,
    bytes: &'a [u8],
    prefix_only: bool,
    output: Option<Writer<'_, Vec<u8>>>,
) -> (String, Cow<'a, [u8]>) {
    reader.reset();
    let mut rest = bytes;
    let (to, encoded) = route(
        reader,
        |r| {
            rest = &rest[r.feed(rest)..];
            if rest.is_empty() {
                r.end_input();
            }
        },
        prefix_only,
        output,
    );
    (to, encoded.map_or(Cow::Borrowed(bytes), Cow::Owned))
}

fn deliver<'a>(
    frames: impl Iterator<Item = (String, Cow<'a, [u8]>)>,
) -> Outbox<'a> {
    let mut queues = Outbox::new();
    for (to, packet) in frames {
        queues.entry(to).or_default().push(packet);
    }
    queues
}

// One incoming stream shares tables across stanzas. Each outgoing
// stanza starts a fresh document for its destination.
fn stream_packets<R: EventSource>(
    mut reader: R,
    mut refill: impl FnMut(&mut R),
    g: &Grammars<'_>,
    opts: &Options,
) -> Outbox<'static> {
    let mut w = writer(g, opts);
    let mut queues = Outbox::new();
    let mut to = String::new();
    let mut in_stanza = false;
    refill(&mut reader);
    loop {
        match reader.next().unwrap() {
            Step::NeedInput => refill(&mut reader),
            Step::End => return queues,
            Step::Event(event, meta) => {
                match event {
                    Event::StartElement(n) if meta.depth == 2 => {
                        assert!(
                            n.uri() == "jabber:client"
                                && matches!(
                                    n.local_name(),
                                    "message" | "presence" | "iq"
                                )
                        );
                        w.start_document().unwrap();
                        in_stanza = true;
                    }
                    Event::Attribute(n, v)
                        if meta.depth == 2 && n.is("", "to") =>
                    {
                        to.push_str(v.as_str().unwrap());
                    }
                    _ => {}
                }
                if in_stanza {
                    w.event(&event).unwrap();
                    if matches!(event, Event::EndElement(_)) && meta.depth == 1
                    {
                        w.end_document().unwrap();
                        queues
                            .entry(std::mem::take(&mut to))
                            .or_default()
                            .push(Cow::Owned(w.reset(Vec::new())));
                        in_stanza = false;
                    }
                }
            }
        }
    }
}

fn encode_reference(
    g: &Grammars<'_>,
    opts: &Options,
    mut xml: &[u8],
) -> Vec<u8> {
    let mut source: XmlReader = XmlReader::new(XmlConfig::new(), g);
    let mut w = writer(g, opts);
    loop {
        xml = &xml[source.feed(xml)..];
        if xml.is_empty() {
            source.end_input();
        }
        if exi::transcode(&mut source, &mut w).unwrap() == exi::Status::End {
            return w.into_sink();
        }
    }
}

pub(super) fn bench(t: &Timing) {
    let pool = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let empty = GrammarSet::schemaless();
    let schemaless = empty.attach(&pool).unwrap();
    let options = |coding| Options::builder().coding(coding).build().unwrap();
    let bit = options(Coding::BitPacked);
    let byte = options(Coding::ByteAligned);
    let mut csv = String::from(
        "session,route,feed_bytes,stanzas,input_bytes,output_bytes,median_ns,stanzas_per_s\n",
    );
    let mut writer_csv =
        String::from("session,representation,stanzas,median_ns\n");
    for session in ["chat", "iot", "commands"] {
        let read = |part| {
            std::fs::read_to_string(common::package(&format!(
                "benches/xmpp/{session}-{part}.xml"
            )))
            .expect("generate XMPP sessions first")
        };
        let mut learn = SchemaInference::new().fit(Fit::General);
        for stanza in read("train").lines() {
            learn.document(stanza.as_bytes()).unwrap();
        }
        let schema = learn.grammars().unwrap();
        let g = schema.attach(&pool).unwrap();
        let text = read("test");
        let xml: Vec<_> = text.lines().map(str::as_bytes).collect();
        let packets: Vec<_> =
            xml.iter().map(|s| xml_packet(&g, s, &bit).1).collect();
        let untyped: Vec<_> =
            xml.iter().map(|s| xml_packet(&schemaless, s, &bit).1).collect();
        let expected = |opts: &Options| {
            deliver(xml.iter().map(|s| {
                let mut address = String::new();
                XmlReader::<4096>::visit_document(
                    XmlConfig::new(),
                    &g,
                    s,
                    1,
                    |_, tag| {
                        if let Some(tag) = tag {
                            if let Some((_, to)) =
                                tag.attributes().find(|(a, _)| a.is("", "to"))
                            {
                                address.push_str(to);
                            }
                        }
                        Ok(())
                    },
                )
                .unwrap();
                (address, Cow::Owned(encode_reference(&g, opts, s)))
            }))
        };
        let stream = format!(
            "<stream:stream xmlns:stream='http://etherx.jabber.org/streams' xmlns='jabber:client'>{text}</stream:stream>"
        );
        let stream_exi = encode_reference(&g, &bit, stream.as_bytes());
        let expected_bit = expected(&bit);
        let expected_byte = expected(&byte);
        for (mode, feed_bytes) in [
            ("exi-forward", 0),
            ("exi-validate-forward", 0),
            ("exi-to-byte", 0),
            ("exi-to-informed", 0),
            ("exi-to-informed-grouped", 0),
            ("exi-to-byte-grouped", 0),
            ("xml-to-bit", 0),
            ("xml-to-bit-grouped", 0),
            ("exi-stream-to-bit", 4096),
            ("exi-stream-to-bit", 64),
            ("xml-stream-to-bit", 4096),
            ("xml-stream-to-bit", 64),
        ] {
            let run = || {
                if mode == "exi-stream-to-bit" {
                    let r: Reader = Reader::new(
                        ReaderConfig::new(&g).options(bit.clone()),
                    )
                    .unwrap();
                    let mut rest = stream_exi.as_slice();
                    return stream_packets(
                        r,
                        |r| {
                            let count =
                                r.feed(&rest[..rest.len().min(feed_bytes)]);
                            rest = &rest[count..];
                            if rest.is_empty() {
                                r.end_input();
                            }
                        },
                        &g,
                        &bit,
                    );
                }
                if mode == "xml-stream-to-bit" {
                    let r: XmlReader = XmlReader::new(XmlConfig::new(), &g);
                    let mut rest = stream.as_bytes();
                    return stream_packets(
                        r,
                        |r| {
                            let count =
                                r.feed(&rest[..rest.len().min(feed_bytes)]);
                            rest = &rest[count..];
                            if rest.is_empty() {
                                r.end_input();
                            }
                        },
                        &g,
                        &bit,
                    );
                }
                if mode.starts_with("xml-to-bit") {
                    return deliver(xml.iter().map(|s| {
                        if mode.ends_with("-grouped") {
                            let mut r: XmlReader =
                                XmlReader::new(XmlConfig::new(), &g);
                            let mut rest = *s;
                            return grouped_packet(
                                &mut r,
                                |r| {
                                    rest = &rest[r.feed(rest)..];
                                    if rest.is_empty() {
                                        r.end_input();
                                    }
                                },
                                writer(&g, &bit),
                            );
                        }
                        let (to, p) = xml_packet(&g, s, &bit);
                        (to, Cow::Owned(p))
                    }));
                }
                let (src, frames) = if mode.starts_with("exi-to-informed") {
                    (&schemaless, &untyped)
                } else {
                    (&g, &packets)
                };
                let mut reader =
                    Reader::new(ReaderConfig::new(src).options(bit.clone()))
                        .unwrap();
                deliver(frames.iter().map(|p| {
                    if mode.ends_with("-grouped") {
                        let opts = if mode.starts_with("exi-to-byte") {
                            &byte
                        } else {
                            &bit
                        };
                        let mut rest = p.as_slice();
                        reader.reset();
                        return grouped_packet(
                            &mut reader,
                            |r| {
                                rest = &rest[r.feed(rest)..];
                                if rest.is_empty() {
                                    r.end_input();
                                }
                            },
                            writer(&g, opts),
                        );
                    }
                    let output = match mode {
                        "exi-to-byte" => Some(writer(&g, &byte)),
                        "exi-to-informed" => Some(writer(&g, &bit)),
                        _ => None,
                    };
                    exi_packet(&mut reader, p, mode == "exi-forward", output)
                }))
            };
            let reference = if mode.starts_with("exi-to-byte") {
                &expected_byte
            } else {
                &expected_bit
            };
            assert!(
                run() == *reference,
                "{session} {mode}: destination, order or payload differs"
            );
            let input: usize = if mode == "exi-stream-to-bit" {
                stream_exi.len()
            } else if mode == "xml-stream-to-bit" {
                stream.len()
            } else if mode.starts_with("xml-to-bit") {
                xml.iter().map(|s| s.len()).sum()
            } else if mode.starts_with("exi-to-informed") {
                untyped.iter().map(Vec::len).sum()
            } else {
                packets.iter().map(Vec::len).sum()
            };
            let output: usize =
                reference.values().flatten().map(|p| p.len()).sum();
            let (stats, _) = time_op(t, || {
                black_box(run());
            });
            let rate = xml.len() as f64 / stats.median.as_secs_f64();
            println!(
                "{session} {mode} {feed_bytes}: {:.2} ms, {rate:.0} stanzas/s",
                stats.median.as_secs_f64() * 1000.
            );
            writeln!(
                csv,
                "{session},{mode},{feed_bytes},{},{input},{output},{},{rate:.0}",
                xml.len(),
                stats.median.as_nanos()
            )
            .unwrap();
        }
        let mut reader: Reader =
            Reader::new(ReaderConfig::new(&schemaless).options(bit.clone()))
                .unwrap();
        let events = untyped
            .iter()
            .map(|frame| {
                let mut events = Vec::new();
                reader.reset();
                reader.decode_all(frame, &mut events).unwrap();
                events
            })
            .collect();
        grouped::compare_writers(
            session,
            t,
            events,
            &packets,
            &g,
            &bit,
            &mut writer_csv,
        );
    }
    std::fs::write(common::out_dir().join("exi-router.csv"), csv).unwrap();
    std::fs::write(
        common::out_dir().join("exi-router-writer.csv"),
        writer_csv,
    )
    .unwrap();
    common::write_meta("exi-router");
}
