//! XML text: the whole-document `visit` and `next` must give the same
//! events, error and final position, and reading in pieces the same
//! events.
#![no_main]

use exi::grammar::GrammarSet;
use exi::strings::{GlobalConfig, GlobalStrings};
use exi::xml::{XmlConfig, XmlReader};
use exi::{ErrorKind, EventMeta, OwnedEvent, Position, Step};
use libfuzzer_sys::fuzz_target;

type Run = (Vec<(OwnedEvent, EventMeta)>, Option<ErrorKind>, Position);

fn pull(r: &mut XmlReader<'_>) -> Run {
    let mut out = Vec::new();
    let error = loop {
        match r.next() {
            Ok(Step::Event(e, m)) => out.push((e.to_owned(), m)),
            Ok(Step::End) => break None,
            Ok(Step::NeedInput) => unreachable!("all input given"),
            Err(e) => break Some(e.kind()),
        }
    };
    (out, error, r.position())
}

fuzz_target!(|data: &[u8]| {
    let Some((&flags, xml)) = data.split_first() else { return };
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let set = GrammarSet::schemaless();
    let g = set.attach(&strings).unwrap();
    let cfg = XmlConfig::new()
        .report_comments(flags & 1 != 0)
        .report_pis(flags & 2 != 0)
        .report_doctype(flags & 4 != 0);

    let pulled = pull(&mut XmlReader::from_slice(cfg.clone(), &g, xml));
    let mut r: XmlReader = XmlReader::from_slice(cfg.clone(), &g, xml);
    let mut visited = Vec::new();
    let result = r.visit(|e, m| {
        visited.push((e.to_owned(), *m));
        Ok(())
    });
    let visited = (visited, result.err().map(|e| e.kind()), r.position());
    assert!(pulled == visited, "visit differs from next");

    // In pieces of 1 to 64 bytes: the same events. Positions count the
    // input read so far, so they may differ.
    let piece = (flags >> 3) as usize % 64 + 1;
    let mut r: XmlReader = XmlReader::new(cfg, &g);
    let mut events = Vec::new();
    let mut rest = xml;
    let error = 'read: loop {
        let n = r.feed(&rest[..rest.len().min(piece)]);
        rest = &rest[n..];
        if rest.is_empty() {
            r.end_input();
        }
        loop {
            match r.next() {
                Ok(Step::Event(e, _)) => events.push(e.to_owned()),
                Ok(Step::NeedInput) => break,
                Ok(Step::End) => break 'read None,
                Err(e) => break 'read Some(e.kind()),
            }
        }
    };
    let whole: Vec<OwnedEvent> = pulled.0.into_iter().map(|(e, _)| e).collect();
    assert_eq!(error, pulled.1, "pieces end differently");
    assert!(events == whole, "pieces give other events");
});
