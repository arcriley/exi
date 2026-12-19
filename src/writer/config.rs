// src/writer/config.rs
//
// EXI writer configuration
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

#[cfg(doc)]
use super::Writer;
use super::WriterConfig;
use crate::grammar::Grammars;
use crate::{Header, Limits, Options, Sequence};

impl<'g> WriterConfig<'g> {
    /// Writes streams with `options` informed by `grammars`: one stream, options in the
    /// header, no cookie, default limits.
    ///
    /// ```
    /// use exi::{Coding, EventSink, Options, Reader, ReaderConfig, Writer, WriterConfig};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let mut w = Writer::new(Vec::new(), WriterConfig::new(byte.clone(), &grammars))?;
    /// w.start_element("a")?;
    /// w.end_element()?;
    /// w.end_document()?;
    /// let bytes = w.into_sink();
    /// assert_eq!(bytes[0], 0xA0);                              // options follow
    /// // So a reader needs no options of its own.
    /// let mut r: Reader = Reader::new(ReaderConfig::new(&grammars))?;
    /// r.feed(&bytes);
    /// r.end_input();
    /// r.next()?;
    /// assert_eq!(r.options(), Some(&byte));
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn new(options: Options, grammars: &'g Grammars<'g>) -> Self {
        WriterConfig {
            options,
            grammars,
            header: Header::default(),
            sequence: Sequence::Single,
            limits: Limits::new(),
            count_deviations: false,
            deflate_level: 6,
            canonical: false,
            utc_time: false,
        }
    }
    /// Canonical EXI: the same events, options
    /// and grammars always give the same octets, in this writer and in
    /// other implementations of EXI C14N. Refuses a header with the
    /// cookie and `Coding::Compression` (use pre-compression).
    ///
    /// ```
    /// use exi::{grammar::GrammarSet, strings::*, *};
    /// let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let set = GrammarSet::schemaless();
    /// let g = set.attach(&strings)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let write = |canonical: bool| -> Result<Vec<u8>> {
    ///     let cfg = WriterConfig::new(byte.clone(), &g).canonical(canonical);
    ///     let mut w = Writer::new(Vec::new(), cfg)?;
    ///     w.start_element("a")?;
    ///     w.attribute("z", "1")?;
    ///     w.attribute("y", "2")?;
    ///     w.text("x")?;
    ///     w.text("y")?; // merged with the text before
    ///     w.end_element()?;
    ///     w.end_document()?;
    ///     Ok(w.into_sink())
    /// };
    /// assert_ne!(write(false)?, write(true)?);
    /// // Canonical: attributes sorted, one CH. The same as writing them so.
    /// let cfg = WriterConfig::new(byte.clone(), &g);
    /// let mut w = Writer::new(Vec::new(), cfg)?;
    /// w.start_element("a")?;
    /// w.attribute("y", "2")?;
    /// w.attribute("z", "1")?;
    /// w.text("xy")?;
    /// w.end_element()?;
    /// w.end_document()?;
    /// assert_eq!(w.into_sink(), write(true)?);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn canonical(self, on: bool) -> Self {
        WriterConfig { canonical: on, ..self }
    }
    /// With [`canonical`](Self::canonical): date-times with a time zone are written in UTC
    /// (EXI C14N's `utcTime`).
    ///
    /// ```
    /// use exi::{Coding, DateTimeKind, EventSink, Header, OwnedName, Options, Writer, WriterConfig};
    /// use exi::grammar::{GrammarSet, informed::Representation};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// let mut b = GrammarSet::builder();
    /// let dt = b.simple_type(None, Representation::DateTime(DateTimeKind::DateTime));
    /// let ty = b.simple_content_type(None, dt);
    /// let at = b.element(OwnedName::new("", "at"), ty, false);
    /// b.global(at);
    /// let set = b.build()?;
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let grammars = set.attach(&strings)?;
    /// let strict = Options::builder().coding(Coding::ByteAligned).strict(true).build()?;
    /// let write = |utc: bool, when: &str| -> exi::Result<Vec<u8>> {
    ///     let cfg = WriterConfig::new(strict.clone(), &grammars)
    ///         .header(Header::Bare { cookie: false })
    ///         .canonical(true)
    ///         .utc_time(utc);
    ///     let mut w = Writer::new(Vec::new(), cfg)?;
    ///     w.start_element("at")?;
    ///     w.text(when)?;
    ///     w.end_element()?;
    ///     w.end_document()?;
    ///     Ok(w.into_sink())
    /// };
    /// // The same instant: written the same way in UTC, differently without.
    /// let (east, utc) = ("2026-11-25T10:00:00+02:00", "2026-11-25T08:00:00Z");
    /// assert_eq!(write(true, east)?, write(true, utc)?);
    /// assert_ne!(write(false, east)?, write(false, utc)?);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn utc_time(self, on: bool) -> Self {
        WriterConfig { utc_time: on, ..self }
    }
    /// The DEFLATE level, 0 (store) to 9 (smallest), for
    /// `Coding::Compression`; 6 when not set. Readers need no setting:
    /// every level decodes the same way. Above 9 is 9.
    ///
    /// ```
    /// # #[cfg(feature = "compression")] {
    /// use exi::{Coding, EventSink, Options, Reader, ReaderConfig, Step, Writer, WriterConfig};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let deflate = Options::builder().coding(Coding::Compression).build()?;
    /// let write = |level: u32| -> exi::Result<Vec<u8>> {
    ///     let cfg = WriterConfig::new(deflate.clone(), &grammars).deflate_level(level);
    ///     let mut w = Writer::new(Vec::new(), cfg)?;
    ///     w.start_element("log")?;
    ///     for i in 0..300 {
    ///         w.start_element("line")?;
    ///         w.text(format!("event {} of the day", i % 7).as_str())?;
    ///         w.end_element()?;
    ///     }
    ///     w.end_element()?;
    ///     w.end_document()?;
    ///     Ok(w.into_sink())
    /// };
    /// let (stored, smallest) = (write(0)?, write(9)?);
    /// assert!(smallest.len() < stored.len());
    /// assert_eq!(write(99)?, smallest);                        // above 9 is 9
    /// let count = |bytes: &[u8]| -> exi::Result<usize> {
    ///     let mut r: Reader = Reader::new(ReaderConfig::new(&grammars))?;
    ///     r.feed(bytes);
    ///     r.end_input();
    ///     let mut n = 0;
    ///     while let Step::Event(..) = r.next()? { n += 1; }
    ///     Ok(n)
    /// };
    /// assert_eq!(count(&stored)?, count(&smallest)?);
    /// # }
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn deflate_level(self, level: u32) -> Self {
        WriterConfig { deflate_level: level.min(9), ..self }
    }
    /// Count what the schema does not declare (non-strict
    /// schema-informed streams): [`Writer::deviations`].
    ///
    /// ```
    /// use exi::{Coding, DeviationKind, EventSink, OwnedName, Options, Writer, WriterConfig};
    /// use exi::grammar::{GrammarSet, informed::{Prod, Representation}};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// let mut b = GrammarSet::builder();
    /// let string = b.simple_type(None, Representation::String { charset: None });
    /// let ty = b.complex_type(None, vec![
    ///     vec![Prod::At { name: OwnedName::new("", "unit"), ty: string, next: 1 }],
    ///     vec![Prod::EE],
    /// ]);
    /// let reading = b.element(OwnedName::new("", "reading"), ty, false);
    /// b.global(reading);
    /// let set = b.build()?;
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let grammars = set.attach(&strings)?;
    /// let loose = Options::builder().coding(Coding::ByteAligned).build()?;  // not strict
    /// let cfg = WriterConfig::new(loose, &grammars).count_deviations(true);
    /// let mut w = Writer::new(Vec::new(), cfg)?;
    /// w.start_element("reading")?;
    /// w.attribute("unit", "C")?;
    /// w.attribute("where", "attic")?;                          // undeclared
    /// w.end_element()?;
    /// w.end_document()?;
    /// let d = w.deviations().unwrap();
    /// assert_eq!(d.iter().collect::<Vec<_>>(), [(DeviationKind::Attribute, "{}reading", "{}where", 1)]);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn count_deviations(self, on: bool) -> Self {
        WriterConfig { count_deviations: on, ..self }
    }
    /// What the header holds: [`Header`]. Options in it by default.
    ///
    /// ```
    /// use exi::{Coding, EventSink, Header, Options, Writer, WriterConfig};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let write = |h: Header| -> exi::Result<Vec<u8>> {
    ///     let mut w = Writer::new(Vec::new(), WriterConfig::new(byte.clone(), &grammars).header(h))?;
    ///     w.start_element("a")?;
    ///     w.end_element()?;
    ///     w.end_document()?;
    ///     Ok(w.into_sink())
    /// };
    /// let body = [0x01, 0x02, b'a', 0x00];
    /// assert_eq!(write(Header::Bare { cookie: false })?, [&[0x80][..], &body].concat());
    /// assert_eq!(write(Header::Bare { cookie: true })?, [&b"$EXI\x80"[..], &body].concat());
    /// assert_eq!(write(Header::WithOptions { cookie: false })?[..3], [0xA0, 0x00, 0x4A]);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn header(self, h: Header) -> Self {
        WriterConfig { header: h, ..self }
    }
    /// How streams follow each other: [`Sequence`]. Frames are fragments, byte-aligned;
    /// [`Writer::end_frame`] has an example.
    ///
    /// ```
    /// use exi::{Coding, ErrorKind, Options, Sequence, Writer, WriterConfig};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let frag = Options::builder().coding(Coding::ByteAligned).fragment(true).build()?;
    /// let doc = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let frames = |o: Options| WriterConfig::new(o, &grammars).sequence(Sequence::Frames);
    /// assert!(Writer::new(Vec::new(), frames(frag)).is_ok());
    /// assert_eq!(Writer::new(Vec::new(), frames(doc)).err().unwrap().kind(), ErrorKind::Arg);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn sequence(self, s: Sequence) -> Self {
        WriterConfig { sequence: s, ..self }
    }
    /// The [`Limits`] events are checked against.
    ///
    /// ```
    /// use exi::{Coding, ErrorKind, EventSink, Limits, Options, Writer, WriterConfig};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let cfg = WriterConfig::new(byte, &grammars).limits(Limits::new().max_depth(2));
    /// let mut w = Writer::new(Vec::new(), cfg)?;
    /// w.start_element("a")?;
    /// w.start_element("b")?;
    /// assert_eq!(w.start_element("c").unwrap_err().kind(), ErrorKind::Limit);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn limits(self, l: Limits) -> Self {
        WriterConfig { limits: l, ..self }
    }
}
