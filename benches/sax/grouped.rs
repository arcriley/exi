use exi::{Event, EventSink, EventSource, Step, Writer};
use std::borrow::Cow;

// All name parts are adjacent in the per-tag string buffer.
struct SavedName {
    start: usize,
    local: usize,
    prefix: usize,
    end: Option<usize>,
}

fn save_text(text: &mut String, value: &str) -> std::ops::Range<usize> {
    let start = text.len();
    text.push_str(value);
    start..text.len()
}

impl SavedName {
    fn new(text: &mut String, name: exi::Name<'_>) -> Self {
        let uri = save_text(text, name.uri());
        let local = save_text(text, name.local_name());
        let end = name.prefix().map(|p| save_text(text, p).end);
        Self { start: uri.start, local: local.start, prefix: local.end, end }
    }

    fn name<'a>(&self, text: &'a str) -> exi::Name<'a> {
        let n = exi::Name::new(
            &text[self.start..self.local],
            &text[self.local..self.prefix],
        );
        match self.end {
            Some(end) => n.with_prefix(&text[self.prefix..end]),
            None => n,
        }
    }
}

enum SavedValue {
    Text(std::ops::Range<usize>),
    Typed(exi::OwnedValue),
}

// Experimental adapter: next() lends one event at a time. Keep tag
// fields until the first content event, then lend the complete tag to
// the writer.
pub(super) fn grouped_packet<'a, R: EventSource>(
    reader: &mut R,
    mut refill: impl FnMut(&mut R),
    mut writer: Writer<'_, Vec<u8>>,
) -> (String, Cow<'a, [u8]>) {
    let mut to = String::new();
    let mut tag = None;
    let mut text = String::new();
    let mut attrs: Vec<(SavedName, SavedValue)> = Vec::new();
    let mut ns = Vec::<(String, String, bool)>::new();
    loop {
        refill(reader);
        loop {
            match reader.next().unwrap() {
                Step::End => return (to, Cow::Owned(writer.into_sink())),
                Step::NeedInput => break,
                Step::Event(e, m) => {
                    match e {
                        Event::Attribute(n, v) => {
                            if m.depth == 1 && n.is("", "to") {
                                to.push_str(v.as_str().unwrap());
                            }
                            if tag.is_none() {
                                writer.event(&e).unwrap();
                                continue;
                            }
                            let name = SavedName::new(&mut text, n);
                            let value = match v {
                                exi::Value::Str(s) => {
                                    SavedValue::Text(save_text(&mut text, s))
                                }
                                _ => SavedValue::Typed(v.to_owned()),
                            };
                            attrs.push((name, value));
                            continue;
                        }
                        Event::Namespace(n) if tag.is_some() => {
                            ns.push((
                                n.prefix.into(),
                                n.uri.into(),
                                n.local_element_ns,
                            ));
                            continue;
                        }
                        _ => {}
                    }
                    if let Some(name) = tag.take() {
                        let fields: Vec<_> = attrs
                            .iter()
                            .map(|(n, v)| {
                                (
                                    n.name(&text),
                                    match v {
                                        SavedValue::Text(range) => {
                                            exi::Value::Str(
                                                &text[range.clone()],
                                            )
                                        }
                                        SavedValue::Typed(v) => v.as_value(),
                                    },
                                )
                            })
                            .collect();
                        let declarations: Vec<_> = ns
                            .iter()
                            .map(|(p, u, local)| exi::NsDecl {
                                prefix: p,
                                uri: u,
                                local_element_ns: *local,
                            })
                            .collect();
                        writer
                            .write_tag(
                                SavedName::name(&name, &text),
                                &declarations,
                                &fields,
                            )
                            .unwrap();
                        text.clear();
                        attrs.clear();
                        ns.clear();
                    }
                    if let Event::StartElement(n) = e {
                        if m.depth == 1 {
                            assert!(
                                n.uri() == "jabber:client"
                                    && matches!(
                                        n.local_name(),
                                        "message" | "presence" | "iq"
                                    )
                            );
                        }
                        tag = Some(SavedName::new(&mut text, n));
                    } else {
                        writer.event(&e).unwrap();
                    }
                }
            }
        }
    }
}

// Measure the writer alone when the producer already has complete tags.
enum Part<'a> {
    Tag(
        exi::Name<'a>,
        Vec<exi::NsDecl<'a>>,
        Vec<(exi::Name<'a>, exi::Value<'a>)>,
    ),
    Event(Event<'a>),
}

pub(super) fn compare_writers(
    session: &str,
    t: &super::Timing,
    input: Vec<Vec<exi::OwnedEvent>>,
    expected: &[Vec<u8>],
    g: &exi::grammar::Grammars<'_>,
    opts: &exi::Options,
    csv: &mut String,
) {
    use std::{fmt::Write, hint::black_box};
    let prepared: Vec<Vec<_>> = input
        .iter()
        .map(|frame| {
            let mut parts = Vec::new();
            for event in frame {
                match (event.as_event(), parts.last_mut()) {
                    (Event::StartElement(n), _) => {
                        parts.push(Part::Tag(n, Vec::new(), Vec::new()))
                    }
                    (Event::Namespace(ns), Some(Part::Tag(_, decls, _))) => {
                        decls.push(ns)
                    }
                    (Event::Attribute(n, v), Some(Part::Tag(_, _, attrs))) => {
                        attrs.push((n, v))
                    }
                    (e, _) => parts.push(Part::Event(e)),
                }
            }
            parts
        })
        .collect();
    for grouped in [false, true] {
        let run = || {
            prepared
                .iter()
                .map(|frame| {
                    let mut w = super::writer(g, opts);
                    for part in frame {
                        match part {
                            Part::Tag(n, ns, attrs) if grouped => {
                                w.write_tag(*n, ns, attrs).unwrap()
                            }
                            Part::Tag(n, ns, attrs) => {
                                w.event(&Event::StartElement(*n)).unwrap();
                                for decl in ns {
                                    w.event(&Event::Namespace(*decl)).unwrap();
                                }
                                for (name, value) in attrs {
                                    w.event(&Event::Attribute(*name, *value))
                                        .unwrap();
                                }
                            }
                            Part::Event(e) => w.event(e).unwrap(),
                        }
                    }
                    w.into_sink()
                })
                .collect::<Vec<_>>()
        };
        assert!(
            run() == expected,
            "{session}: prepared writer output differs"
        );
        let (stats, _) = super::time_op(t, || {
            black_box(run());
        });
        let mode = if grouped { "tags" } else { "events" };
        println!(
            "{session} prepared-{mode}: {:.2} ms",
            stats.median.as_secs_f64() * 1000.
        );
        writeln!(
            csv,
            "{session},{mode},{},{}",
            input.len(),
            stats.median.as_nanos()
        )
        .unwrap();
    }
}
