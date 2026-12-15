// Rust stanza routing on namespace-aware SAX boundaries.
use super::{LibXml2, Sax, Timing, common, time_op};
use exi::grammar::Grammars;
use exi::xml::{XmlConfig, XmlReader};
use std::ffi::{CStr, c_int, c_void};
use std::hint::black_box;
use std::ptr;

const CLIENT: &[u8] = b"jabber:client";

#[derive(Default, PartialEq, Debug)]
struct Router {
    pending: Option<Vec<u8>>,
    delivered: Vec<Vec<u8>>,
}

impl Router {
    fn open(&mut self, uri: &[u8], local: &[u8], to: &[u8]) {
        if uri == CLIENT && matches!(local, b"message" | b"presence" | b"iq") {
            self.pending = Some(to.to_vec());
        }
    }

    fn close(&mut self) {
        if let Some(to) = self.pending.take() {
            self.delivered.push(to);
        }
    }
}

fn exi_route(g: &Grammars<'_>, xml: &[u8], chunk: usize) -> Router {
    let mut router = Router::default();
    let mut visit =
        |name: exi::Name<'_>, tag: Option<exi::xml::StartTag<'_>>| {
            if let Some(tag) = tag {
                let to = tag
                    .attributes()
                    .find(|(a, _)| a.is("", "to"))
                    .map_or("", |(_, v)| v);
                router.open(
                    name.uri().as_bytes(),
                    name.local_name().as_bytes(),
                    to.as_bytes(),
                );
            } else {
                router.close();
            }
            Ok(())
        };
    if chunk == 0 {
        XmlReader::<4096>::visit_document(XmlConfig::new(), g, xml, 2, visit)
            .unwrap();
        return router;
    }
    let mut r: XmlReader = XmlReader::new(XmlConfig::new(), g);
    let mut parts = xml.chunks(chunk).peekable();
    while let Some(mut part) = parts.next() {
        while !part.is_empty() {
            part = &part[r.feed(part)..];
            if parts.peek().is_none() && part.is_empty() {
                r.end_input();
            }
            r.visit_elements(2, &mut visit).unwrap();
        }
    }
    router
}

#[derive(Default)]
struct Context {
    depth: usize,
    router: Router,
}

unsafe extern "C" fn open(
    user: *mut c_void,
    local: *const u8,
    _: *const u8,
    uri: *const u8,
    _: c_int,
    _: *mut *const u8,
    count: c_int,
    _: c_int,
    attrs: *mut *const u8,
) {
    // libxml2 owns all names and five-pointer attribute records for
    // this callback.
    unsafe {
        let ctx = &mut *user.cast::<Context>();
        ctx.depth += 1;
        if ctx.depth != 2 || uri.is_null() {
            return;
        }
        let mut to: &[u8] = b"";
        for i in 0..count as usize {
            let a = attrs.add(i * 5);
            if (*a.add(2)).is_null()
                && CStr::from_ptr((*a).cast()).to_bytes() == b"to"
            {
                let start = *a.add(3);
                to = std::slice::from_raw_parts(
                    start,
                    (*a.add(4)).offset_from(start) as usize,
                );
                break;
            }
        }
        ctx.router.open(
            CStr::from_ptr(uri.cast()).to_bytes(),
            CStr::from_ptr(local.cast()).to_bytes(),
            to,
        );
    }
}

unsafe extern "C" fn close(
    user: *mut c_void,
    _: *const u8,
    _: *const u8,
    _: *const u8,
) {
    unsafe {
        let ctx = &mut *user.cast::<Context>();
        if ctx.depth == 2 {
            ctx.router.close();
        }
        ctx.depth -= 1;
    }
}

fn xml2_route(lib: &LibXml2, xml: &[u8], chunk: usize) -> Router {
    let mut ctx = Context::default();
    unsafe {
        // Only the two namespace-aware callbacks are installed.
        let mut sax: Sax = std::mem::zeroed();
        sax.initialized = 0xDEEDBEAF; // XML_SAX2_MAGIC
        sax.start_element_ns = open as *mut c_void;
        sax.end_element_ns = close as *mut c_void;
        if chunk == 0 {
            assert_eq!(
                (lib.parse)(
                    &mut sax,
                    ptr::from_mut(&mut ctx).cast(),
                    xml.as_ptr().cast(),
                    xml.len() as c_int
                ),
                0
            );
            return ctx.router;
        }
        let p = (lib.push_new)(
            &mut sax,
            ptr::from_mut(&mut ctx).cast(),
            ptr::null(),
            0,
            ptr::null(),
        );
        assert!(!p.is_null());
        let mut parts = xml.chunks(chunk).peekable();
        while let Some(part) = parts.next() {
            assert_eq!(
                (lib.chunk)(
                    p,
                    part.as_ptr().cast(),
                    part.len() as c_int,
                    i32::from(parts.peek().is_none())
                ),
                0
            );
        }
        (lib.free)(p);
    }
    ctx.router
}

pub(super) fn bench(g: &Grammars<'_>, lib: &LibXml2, timing: &Timing) {
    println!("session chunk_bytes(0=whole) parser median_ms stanzas/s");
    for name in ["chat", "iot", "commands"] {
        let path = common::package(&format!("benches/xmpp/{name}-test.xml"));
        let stanzas =
            std::fs::read(path).expect("generate the XMPP sessions first");
        let mut xml = b"<stream:stream xmlns:stream='http://etherx.jabber.org/streams' xmlns='jabber:client'>".to_vec();
        xml.extend(stanzas);
        xml.extend(b"</stream:stream>");
        for chunk in [0, 64, 4096] {
            let expected = xml2_route(lib, &xml, chunk);
            assert_eq!(expected.delivered.len(), 1500);
            assert_eq!(exi_route(g, &xml, chunk), expected);
            for parser in ["libxml2", "libexi"] {
                let run = || {
                    let result = if parser == "libxml2" {
                        xml2_route(lib, &xml, chunk)
                    } else {
                        exi_route(g, &xml, chunk)
                    };
                    black_box(result);
                };
                let (stats, _) = time_op(timing, run);
                let sec = stats.median.as_secs_f64();
                println!(
                    "{name} {chunk} {parser} {:.3} {:.0}",
                    sec * 1000.,
                    expected.delivered.len() as f64 / sec
                );
            }
        }
    }
}
