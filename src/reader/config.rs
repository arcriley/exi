// src/reader/config.rs
//
// EXI reader configuration
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use super::{ReaderConfig, Sequence};
use crate::grammar::Grammars;
use crate::{Limits, Options};

impl<'g> ReaderConfig<'g> {
    /// Reads streams informed by `grammars`, with the header's options,
    /// as one stream, in normal mode, with default limits.
    ///
    /// ```
    /// use exi::{Coding, ErrorKind, Reader, ReaderConfig, Step};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// // <a/> with its options in the header: byte-aligned.
    /// let mut r: Reader = Reader::new(ReaderConfig::new(&grammars))?;
    /// r.feed(&[0xA0, 0x00, 0x4A, 0x01, 0x02, b'a', 0x00]);
    /// r.end_input();
    /// let mut n = 0;
    /// while let Step::Event(..) = r.next()? { n += 1; }
    /// assert_eq!(n, 4);                                        // SD SE EE ED
    /// assert_eq!(r.options().unwrap().coding(), Coding::ByteAligned);
    ///
    /// // A bare header, and no options given: nothing says how to read the body.
    /// let mut r: Reader = Reader::new(ReaderConfig::new(&grammars))?;
    /// r.feed(&[0x80, 0x01, 0x02, b'a', 0x00]);
    /// r.end_input();
    /// assert_eq!(r.next().unwrap_err().kind(), ErrorKind::Header);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn new(grammars: &'g Grammars<'g>) -> Self {
        ReaderConfig {
            grammars,
            options: None,
            sequence: Sequence::Single,
            limits: Limits::new(),
        }
    }
    /// Options agreed out of band, used only when the header carries
    /// none.
    ///
    /// ```
    /// use exi::{Coding, Options, Reader, ReaderConfig, Step};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let bits = Options::builder().coding(Coding::BitPacked).build()?;
    /// // A bare header: the given options are used.
    /// let mut r: Reader = Reader::new(ReaderConfig::new(&grammars).options(byte))?;
    /// r.feed(&[0x80, 0x01, 0x02, b'a', 0x00]);
    /// r.end_input();
    /// r.next()?;
    /// assert_eq!(r.options().unwrap().coding(), Coding::ByteAligned);
    /// // Options in the header govern over the given ones.
    /// let mut r: Reader = Reader::new(ReaderConfig::new(&grammars).options(bits))?;
    /// r.feed(&[0xA0, 0x00, 0x4A, 0x01, 0x02, b'a', 0x00]);
    /// r.end_input();
    /// r.next()?;
    /// assert_eq!(r.options().unwrap().coding(), Coding::ByteAligned);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn options(self, o: Options) -> Self {
        ReaderConfig { options: Some(o), ..self }
    }
    /// How streams follow each other: [`Sequence`].
    ///
    /// ```
    /// use exi::{Coding, ErrorKind, Event, Options, Reader, ReaderConfig, Sequence, Step};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// // Two <a/> streams back to back, each with its own header.
    /// let cfg = ReaderConfig::new(&grammars).options(byte.clone()).sequence(Sequence::Streams);
    /// let mut r: Reader = Reader::new(cfg)?;
    /// r.feed(&[0x80, 0x01, 0x02, b'a', 0x00, 0x80, 0x01, 0x02, b'a', 0x00]);
    /// r.end_input();
    /// let mut documents = 0;
    /// loop {
    ///     match r.next()? {
    ///         Step::Event(Event::EndDocument, _) => documents += 1,
    ///         Step::Event(..) => {}
    ///         _ => break,
    ///     }
    /// }
    /// assert_eq!(documents, 2);
    /// // Frames are fragments, byte-aligned.
    /// let cfg = ReaderConfig::new(&grammars).options(byte).sequence(Sequence::Frames);
    /// assert_eq!(Reader::<64>::new(cfg).err().unwrap().kind(), ErrorKind::Arg);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn sequence(self, s: Sequence) -> Self {
        ReaderConfig { sequence: s, ..self }
    }
    /// The [`Limits`] input is checked against.
    ///
    /// ```
    /// use exi::{Coding, ErrorKind, Limits, Options, Reader, ReaderConfig, Step};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let read = |limits: Limits| -> exi::Result<()> {
    ///     let cfg = ReaderConfig::new(&grammars).options(byte.clone()).limits(limits);
    ///     let mut r: Reader = Reader::new(cfg)?;
    ///     // <r><a/></r>: depth 2.
    ///     r.feed(&[0x80, 0x01, 0x02, b'r', 0x02, 0x01, 0x02, b'a', 0x00, 0x00]);
    ///     r.end_input();
    ///     while let Step::Event(..) = r.next()? {}
    ///     Ok(())
    /// };
    /// read(Limits::new().max_depth(2))?;
    /// assert_eq!(read(Limits::new().max_depth(1)).unwrap_err().kind(), ErrorKind::Limit);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn limits(self, l: Limits) -> Self {
        ReaderConfig { limits: l, ..self }
    }
}
