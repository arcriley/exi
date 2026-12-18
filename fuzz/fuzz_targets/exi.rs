//! EXI streams, schema-less and with a strict schema: pulling with
//! `next`, `transcode` (the reader's batch `drain`) and `decode_all` in
//! pieces must agree.
#![no_main]

use exi::grammar::GrammarSet;
use exi::strings::{GlobalConfig, GlobalStrings};
use exi::{ErrorKind, OwnedEvent, Reader, ReaderConfig, Status, Step};
use libfuzzer_sys::fuzz_target;
use std::sync::OnceLock;

/// The `.exig` of `fixtures/input/complex.xsd`.
fn complex() -> &'static GrammarSet {
    static SET: OnceLock<GrammarSet> = OnceLock::new();
    SET.get_or_init(|| {
        GrammarSet::from_exig(include_bytes!("../../fixtures/input/complex.exig"))
            .unwrap()
    })
}

type Run = (Vec<OwnedEvent>, Option<ErrorKind>);

fuzz_target!(|data: &[u8]| {
    let Some((&flags, exi)) = data.split_first() else { return };
    let strings = GlobalStrings::new(GlobalConfig::new()).unwrap();
    let schemaless = GrammarSet::schemaless();
    let set = if flags & 1 == 0 { &schemaless } else { complex() };
    let g = set.attach(&strings).unwrap();
    let new = || Reader::<64>::new(ReaderConfig::new(&g)).unwrap();
    // At most about 64 pieces: an event cut into pieces is decoded
    // again from its start for each, so a long value in tiny pieces
    // takes time that grows with the square of its length. Slow peers
    // are the application's to drop (README).
    let piece = ((flags >> 1) as usize % 32 + 1).max(exi.len() / 64);

    // Pull, in pieces.
    let mut r = new();
    let mut pulled = Vec::new();
    let mut rest = exi;
    let error = 'read: loop {
        let n = r.feed(&rest[..rest.len().min(piece)]);
        rest = &rest[n..];
        if rest.is_empty() {
            r.end_input();
        }
        loop {
            match r.next() {
                Ok(Step::Event(e, _)) => pulled.push(e.to_owned()),
                Ok(Step::NeedInput) if rest.is_empty() => {
                    break 'read Some(ErrorKind::Truncated)
                }
                Ok(Step::NeedInput) => break,
                Ok(Step::End) => break 'read None,
                Err(e) => break 'read Some(e.kind()),
            }
        }
    };
    let pulled: Run = (pulled, error);

    // transcode, in the same pieces.
    let mut r = new();
    let mut drained = Vec::new();
    let mut rest = exi;
    let error = loop {
        let n = r.feed(&rest[..rest.len().min(piece)]);
        rest = &rest[n..];
        if rest.is_empty() {
            r.end_input();
        }
        match exi::transcode(&mut r, &mut drained) {
            Ok(Status::End) => break None,
            Ok(Status::NeedInput) if rest.is_empty() => {
                break Some(ErrorKind::Truncated)
            }
            Ok(Status::NeedInput) => {}
            Err(e) => break Some(e.kind()),
        }
    };
    let drained: Run = (drained, error);
    compare("transcode", &pulled, &drained);

    // decode_all, all at once.
    let mut r = new();
    let mut all = Vec::new();
    let error = r.decode_all(exi, &mut all).err().map(|e| e.kind());
    compare("decode_all", &pulled, &(all, error));
});

/// The same events and the same outcome. After an error, a batch path
/// may have stopped before events the pull path returned, so only the
/// shorter list is compared then.
fn compare(path: &str, pulled: &Run, other: &Run) {
    assert_eq!(pulled.1, other.1, "{path} ends differently");
    if pulled.1.is_none() {
        assert!(pulled.0 == other.0, "{path} gives other events");
    } else {
        let n = pulled.0.len().min(other.0.len());
        assert!(pulled.0[..n] == other.0[..n], "{path} gives other events");
    }
}
