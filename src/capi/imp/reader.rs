// src/capi/imp/reader.rs
//
// Reader storage, dispatch and construction
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use crate::reader::{Reader, ReaderConfig};
use crate::xml::{EntityPolicy, XmlConfig, XmlReader};
use crate::{Error, Options, Step};
use std::ffi::CString;
use std::vec::Vec;

use super::*;

/// A reader on the heap. Its ring is inline, up to 64 KiB, so each size
/// is built in a frame of its own rather than all sizes in one.
#[inline(never)]
fn exi_reader<const N: usize>(
    cfg: ReaderConfig<'static>,
) -> crate::Result<Box<Reader<'static, N>>> {
    Reader::new(cfg).map(Box::new)
}

/// As [`exi_reader`], for XML text.
#[inline(never)]
fn xml_reader<const N: usize>(
    cfg: XmlConfig,
    g: &'static Grammars<'static>,
) -> Box<XmlReader<'static, N>> {
    Box::new(XmlReader::new(cfg, g))
}

// Keep the accepted ring sizes, constructors and dispatch in sync.
macro_rules! any_reader {
    ($($exi:ident $xml:ident $size:literal),* $(,)?) => {
        pub(in crate::capi) enum AnyReader {
            $(
                $exi(Box<Reader<'static, $size>>),
                $xml(Box<XmlReader<'static, $size>>),
            )*
        }

        impl AnyReader {
            fn supports_size(size: u32) -> bool {
                matches!(size, $($size)|*)
            }

            fn new(
                size: u32,
                xml: bool,
                cfg: ReaderConfig<'static>,
                xcfg: XmlConfig,
                g: &'static Grammars<'static>,
            ) -> Option<crate::Result<Self>> {
                Some(match (size, xml) {
                    $(
                        ($size, false) => exi_reader(cfg).map(Self::$exi),
                        ($size, true) => Ok(Self::$xml(xml_reader(xcfg, g))),
                    )*
                    _ => return None,
                })
            }
        }

        macro_rules! with_reader {
            ($r:expr, $b:ident => $e:expr) => {
                match $r {
                    $(
                        AnyReader::$exi($b) => $e,
                        AnyReader::$xml($b) => $e,
                    )*
                }
            };
            ($r:expr, $b:ident => $e:expr, xml => $fallback:expr) => {
                match $r {
                    $(AnyReader::$exi($b) => $e,)*
                    _ => $fallback,
                }
            };
        }
    };
}

any_reader!(
    E64 X64 64,
    E256 X256 256,
    E1K X1K 1024,
    E4K X4K 4096,
    E16K X16K 16384,
    E64K X64K 65536,
);

impl AnyReader {
    pub fn feed(&mut self, d: &[u8]) -> usize {
        with_reader!(self, r => r.feed(d))
    }

    pub fn buffer(&mut self) -> &mut [u8] {
        with_reader!(self, r => r.buffer())
    }

    pub fn commit(&mut self, n: usize) {
        with_reader!(self, r => r.commit(n))
    }

    pub fn end_input(&mut self) {
        with_reader!(self, r => r.end_input())
    }

    pub fn next(&mut self) -> crate::Result<Step<'_>> {
        with_reader!(self, r => r.next())
    }

    pub fn end_frame(&mut self) {
        with_reader!(self, r => r.end_frame(), xml => ())
    }

    pub fn options(&self) -> Option<&Options> {
        with_reader!(self, r => r.options(), xml => None)
    }

    /// EXI readers only.
    pub fn skip_element(&mut self) -> Option<crate::Result<crate::Status>> {
        with_reader!(self, r => Some(r.skip_element()), xml => None)
    }

    /// EXI readers only; `false` for XML text.
    pub fn reset(&mut self) -> bool {
        with_reader!(self, r => { r.reset(); true }, xml => false)
    }
}

pub(in crate::capi) struct ReaderObj {
    pub magic: u32,
    /// Dropped before `parts`, which it borrows.
    pub reader: core::mem::ManuallyDrop<AnyReader>,
    pub parts: core::mem::ManuallyDrop<Parts>,
    pub poisoned: bool,
    pub last: Option<Error>,
    pub last_msg: CString,
    pub scratch: Scratch,
    /// The C form of the stream's options and the options it came from;
    /// made again when a stream of `EXI_SEQ_STREAMS` brings others.
    pub options: Option<(Options, exi_options)>,
    /// Schema id texts of `options`, kept while the reader lives.
    pub options_keep: Vec<Box<[u8]>>,
}

impl Drop for ReaderObj {
    fn drop(&mut self) {
        self.magic = MAGIC_FREED;
        // SAFETY: dropped once, reader first.
        unsafe {
            core::mem::ManuallyDrop::drop(&mut self.reader);
            core::mem::ManuallyDrop::drop(&mut self.parts);
        }
    }
}

impl Block for ReaderObj {
    fn poison(&mut self) {
        self.poisoned = true;
    }
}

impl ReaderObj {
    pub fn fail(&mut self, e: Error) -> exi_status {
        self.last_msg = CString::new(e.detail()).unwrap_or_default();
        let s = status_of(e.kind());
        self.last = Some(e);
        self.poisoned = true;
        s
    }

    /// Skips the rest of the current element (`Reader::skip_element`).
    pub fn skip_element(&mut self) -> exi_status {
        if self.poisoned {
            return EXI_E_STATE;
        }
        self.scratch.clear();
        match self.reader.skip_element() {
            None => EXI_E_STATE,
            Some(Ok(crate::Status::End)) => EXI_OK,
            Some(Ok(crate::Status::NeedInput)) => EXI_NEED_INPUT,
            // Outside an element: refused, nothing read.
            Some(Err(e)) if e.kind() == ErrorKind::State => EXI_E_STATE,
            Some(Err(e)) => self.fail(e),
        }
    }

    /// A new stream with the same configuration (`Reader::reset`).
    pub fn reset(&mut self) -> exi_status {
        if !self.reader.reset() {
            return EXI_E_STATE;
        }
        self.poisoned = false;
        self.last = None;
        self.last_msg = CString::default();
        self.scratch.clear();
        self.options = None;
        self.options_keep.clear();
        EXI_OK
    }

    /// The next event into `out`.
    pub fn next(&mut self, out: &mut exi_event) -> exi_status {
        if self.poisoned {
            return EXI_E_STATE;
        }
        self.scratch.clear();
        let step = self.reader.next();
        match step {
            Ok(Step::Event(ev, meta)) => {
                *out = event_to(
                    &mut self.scratch,
                    &ev,
                    meta.depth,
                    meta.flags.contains(crate::ValueFlags::LEXICAL),
                );
                EXI_OK
            }
            Ok(Step::NeedInput) => EXI_NEED_INPUT,
            Ok(Step::End) => EXI_END,
            Err(e) => self.fail(e),
        }
    }
}

/// Builds a reader block.
///
/// # Safety
///
/// As `exi_reader_new`.
pub(in crate::capi) unsafe fn reader_new(
    c: &exi_reader_config,
) -> Option<ReaderObj> {
    let seq = sequence_from(c.sequence)?;
    if c.format > EXI_FORMAT_XML
        || c.flags & !(EXI_RD_XML_DOCTYPE | EXI_RD_XML_PREDEFINED_ONLY) != 0
    {
        return None;
    }
    let size =
        if c.input_buffer_size == 0 { 4096 } else { c.input_buffer_size };
    if !AnyReader::supports_size(size) {
        return None;
    }
    // SAFETY: the caller guarantees the pointers.
    let limits = unsafe { read_limits(c.limits) }?;
    // SAFETY: as above.
    let options = match unsafe { read_optional(c.options) }? {
        // SAFETY: as above.
        Some(o) => Some(unsafe { options_from(&o) }.ok()?),
        None => None,
    };
    // SAFETY: as above.
    let parts = unsafe { Parts::new(c.strings, c.grammars) }?;
    let g = parts.grammars();
    let mut cfg = ReaderConfig::new(g).sequence(seq).limits(limits);
    if let Some(o) = options {
        cfg = cfg.options(o);
    }
    let entities = if c.flags & EXI_RD_XML_PREDEFINED_ONLY != 0 {
        EntityPolicy::PredefinedOnly
    } else {
        EntityPolicy::Internal
    };
    let xcfg = XmlConfig::new()
        .limits(limits)
        .entities(entities)
        .report_doctype(c.flags & EXI_RD_XML_DOCTYPE != 0);
    let reader =
        AnyReader::new(size, c.format == EXI_FORMAT_XML, cfg, xcfg, g)?
            .ok()?;
    Some(ReaderObj {
        magic: MAGIC_READER,
        reader: core::mem::ManuallyDrop::new(reader),
        parts: core::mem::ManuallyDrop::new(parts),
        poisoned: false,
        last: None,
        last_msg: CString::default(),
        scratch: Scratch::default(),
        options: None,
        options_keep: Vec::new(),
    })
}
