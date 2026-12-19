// src/capi/imp/writer.rs
//
// Writer storage, callbacks and construction
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use crate::coding::Sink;
use crate::event::Event;
use crate::writer::{Writer, WriterConfig};
use crate::xml::{PrefixPolicy, XmlWriter, XmlWriterConfig};
use crate::{Error, Header};
use std::ffi::CString;
use std::vec::Vec;

use super::*;

/// Where a C writer's output goes.
pub(in crate::capi) enum CSink {
    /// The callback, its user pointer, and the status it last failed
    /// with.
    Callback(
        extern "C" fn(*mut c_void, *const u8, usize) -> exi_status,
        *mut c_void,
        Option<exi_status>,
    ),
    Buffer(Vec<u8>),
}

impl Sink for CSink {
    fn write(&mut self, octets: &[u8]) -> crate::Result<()> {
        match self {
            CSink::Callback(f, user, failed) => {
                match f(*user, octets.as_ptr(), octets.len()) {
                    EXI_OK => Ok(()),
                    s => {
                        *failed = Some(s);
                        Err(Error::new(
                            ErrorKind::Io,
                            "the write callback failed",
                        ))
                    }
                }
            }
            CSink::Buffer(v) => {
                v.extend_from_slice(octets);
                Ok(())
            }
        }
    }
}

#[allow(clippy::large_enum_variant)] // one per block, on the heap
pub(in crate::capi) enum AnyWriter {
    Exi(Writer<'static, CSink>),
    Xml(XmlWriter<CSink>),
}

impl AnyWriter {
    pub fn event(&mut self, ev: &Event<'_>) -> crate::Result<()> {
        use crate::EventSink;
        match self {
            AnyWriter::Exi(w) => w.event(ev),
            AnyWriter::Xml(w) => w.event(ev),
        }
    }
    pub fn sink(&mut self) -> &mut CSink {
        match self {
            AnyWriter::Exi(w) => w.sink_mut(),
            AnyWriter::Xml(w) => w.sink_mut(),
        }
    }
}

pub(in crate::capi) struct WriterObj {
    pub magic: u32,
    pub writer: core::mem::ManuallyDrop<AnyWriter>,
    pub parts: core::mem::ManuallyDrop<Parts>,
    pub poisoned: bool,
    pub last: Option<Error>,
    pub last_msg: CString,
    pub taken: Vec<u8>,
}

impl Drop for WriterObj {
    fn drop(&mut self) {
        self.magic = MAGIC_FREED;
        // SAFETY: dropped once, writer first.
        unsafe {
            core::mem::ManuallyDrop::drop(&mut self.writer);
            core::mem::ManuallyDrop::drop(&mut self.parts);
        }
    }
}

impl Block for WriterObj {
    fn poison(&mut self) {
        self.poisoned = true;
    }
}

impl WriterObj {
    /// A new stream with the same configuration (`Writer::reset`).
    /// Output not yet taken is dropped.
    pub fn reset(&mut self) -> exi_status {
        let AnyWriter::Exi(w) = &mut *self.writer else {
            return EXI_E_STATE;
        };
        let fresh = match w.sink_mut() {
            CSink::Callback(f, user, _) => CSink::Callback(*f, *user, None),
            CSink::Buffer(_) => CSink::Buffer(Vec::new()),
        };
        w.reset(fresh);
        self.poisoned = false;
        self.last = None;
        self.last_msg = CString::default();
        self.taken.clear();
        EXI_OK
    }

    pub fn run(
        &mut self,
        f: impl FnOnce(&mut AnyWriter) -> crate::Result<()>,
    ) -> exi_status {
        if self.poisoned {
            return EXI_E_STATE;
        }
        match f(&mut self.writer) {
            Ok(()) => EXI_OK,
            Err(e) => {
                self.last_msg = CString::new(e.detail()).unwrap_or_default();
                // A failed callback stops the writer with the
                // callback's own status.
                let s = if let CSink::Callback(_, _, Some(cs)) =
                    self.writer.sink()
                {
                    *cs
                } else {
                    status_of(e.kind())
                };
                if e.is_fatal() {
                    self.poisoned = true;
                }
                self.last = Some(e);
                s
            }
        }
    }
}

/// Builds a writer block.
///
/// # Safety
///
/// As `exi_writer_new`.
pub(in crate::capi) unsafe fn writer_new(
    c: &exi_writer_config,
) -> Option<WriterObj> {
    let seq = sequence_from(c.sequence)?;
    if c.format > EXI_FORMAT_XML
        || c.header & !(EXI_HDR_COOKIE | EXI_HDR_NO_OPTIONS) != 0
        || c.flags
            & !(EXI_WR_XML_DECLARATION | EXI_WR_CANONICAL | EXI_WR_UTC_TIME)
            != 0
    {
        return None;
    }
    // SAFETY: the caller guarantees the pointers.
    let parts = unsafe { Parts::new(c.strings, c.grammars) }?;
    let g = parts.grammars();
    let sink = match c.write {
        Some(f) => CSink::Callback(f, c.write_user, None),
        None => CSink::Buffer(Vec::new()),
    };
    let writer = if c.format == EXI_FORMAT_XML {
        // Of the options, XML text uses only the fragment flag: several
        // top-level elements.
        // SAFETY: the caller guarantees the pointers.
        let fragment = unsafe { read_sized(c.options) }
            .is_some_and(|o| o.flags & EXI_OPT_FRAGMENT != 0);
        AnyWriter::Xml(XmlWriter::new(
            sink,
            XmlWriterConfig::new()
                .declaration(c.flags & EXI_WR_XML_DECLARATION != 0)
                .prefixes(PrefixPolicy::Generate)
                .fragment(fragment),
        ))
    } else {
        // SAFETY: the caller guarantees the pointers.
        let o = unsafe { read_optional(c.options) }?
            .unwrap_or_else(default_options);
        // SAFETY: as above.
        let opts = unsafe { options_from(&o) }.ok()?;
        // SAFETY: as above.
        let limits = unsafe { read_limits(c.limits) }?;
        let cookie = c.header & EXI_HDR_COOKIE != 0;
        let header = if c.header & EXI_HDR_NO_OPTIONS != 0 {
            Header::Bare { cookie }
        } else {
            Header::WithOptions { cookie }
        };
        let cfg = WriterConfig::new(opts, g)
            .header(header)
            .sequence(seq)
            .limits(limits)
            .canonical(c.flags & EXI_WR_CANONICAL != 0)
            .utc_time(c.flags & EXI_WR_UTC_TIME != 0);
        AnyWriter::Exi(Writer::new(sink, cfg).ok()?)
    };
    Some(WriterObj {
        magic: MAGIC_WRITER,
        writer: core::mem::ManuallyDrop::new(writer),
        parts: core::mem::ManuallyDrop::new(parts),
        poisoned: false,
        last: None,
        last_msg: CString::default(),
        taken: Vec::new(),
    })
}
