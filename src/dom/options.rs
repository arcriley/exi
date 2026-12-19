// src/dom/options.rs
//
// Options for XML text
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! How XML text becomes a tree.

/// How [`parse_xml_opts`](super::Document::parse_xml_opts) reads XML text: libxml2's parser
/// options for a tree.
///
/// | Option | Default | Off or on |
/// |---|---|---|
/// | [`ignore_blanks`](Self::ignore_blanks) | off | leaves out whitespace-only text (`XML_PARSE_NOBLANKS`) |
/// | [`comments`](Self::comments) | on | off: comments are read but not kept; the text around one joins |
/// | [`pis`](Self::pis) | on | off: processing instructions likewise |
/// | [`lines`](Self::lines) | on | off: element `line` fields are 0, and the parse does not count lines |
/// | [`limits`](Self::limits) | `Limits::new()` | depth, attributes, value length, names |
///
/// ```
/// use exi::dom::{Document, XmlParseOptions};
/// # use exi::strings::{GlobalConfig, GlobalStrings};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// let doc = Document::parse_xml_opts(&strings, b"<a>x<!--c-->y</a>", &XmlParseOptions::new().comments(false))?;
/// assert_eq!(doc.children(doc.root().unwrap()).count(), 1);
/// assert_eq!(doc.content(doc.root().unwrap()), "xy");
/// # Ok::<(), exi::Error>(())
/// ```
#[cfg(feature = "xml")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct XmlParseOptions {
    pub(super) ignore_blanks: bool,
    pub(super) comments: bool,
    pub(super) pis: bool,
    pub(super) lines: bool,
    pub(super) limits: crate::Limits,
}

#[cfg(feature = "xml")]
impl Default for XmlParseOptions {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "xml")]
impl XmlParseOptions {
    /// The defaults: everything kept, lines counted, default limits.
    ///
    /// ```
    /// use exi::dom::XmlParseOptions;
    /// assert_eq!(XmlParseOptions::new(), XmlParseOptions::default());
    /// ```
    pub const fn new() -> Self {
        XmlParseOptions {
            ignore_blanks: false,
            comments: true,
            pis: true,
            lines: true,
            limits: crate::Limits::new(),
        }
    }

    /// Leave out text that is whitespace only, such as indentation.
    ///
    /// ```
    /// use exi::dom::{Document, XmlParseOptions};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let opts = XmlParseOptions::new().ignore_blanks(true);
    /// let doc = Document::parse_xml_opts(&strings, b"<a>\n  <b/>\n</a>", &opts)?;
    /// assert_eq!(doc.children(doc.root().unwrap()).count(), 1);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub const fn ignore_blanks(mut self, on: bool) -> Self {
        self.ignore_blanks = on;
        self
    }

    /// Keep comments (on by default).
    ///
    /// ```
    /// use exi::dom::{Document, NodeKind, XmlParseOptions};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let doc = Document::parse_xml_opts(&strings, b"<!--c--><a/>", &XmlParseOptions::new().comments(false))?;
    /// assert_eq!(doc.children(doc.document_node()).count(), 1);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub const fn comments(mut self, on: bool) -> Self {
        self.comments = on;
        self
    }

    /// Keep processing instructions (on by default).
    ///
    /// ```
    /// use exi::dom::{Document, XmlParseOptions};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let doc = Document::parse_xml_opts(&strings, b"<a><?p d?></a>", &XmlParseOptions::new().pis(false))?;
    /// assert_eq!(doc.children(doc.root().unwrap()).count(), 0);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub const fn pis(mut self, on: bool) -> Self {
        self.pis = on;
        self
    }

    /// Record each element's line in its `line` field (on by default).
    ///
    /// ```
    /// use exi::dom::{Document, XmlParseOptions, raw::RawNode};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let doc = Document::parse_xml_opts(&strings, b"\n<a/>", &XmlParseOptions::new().lines(false))?;
    /// // The root is a live element of a borrowed document.
    /// assert_eq!(unsafe { (*doc.raw(doc.root().unwrap()).cast::<RawNode>()).line }, 0);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub const fn lines(mut self, on: bool) -> Self {
        self.lines = on;
        self
    }

    /// The limits on depth, attributes, value length and names.
    ///
    /// ```
    /// use exi::dom::{Document, XmlParseOptions};
    /// # use exi::strings::{GlobalConfig, GlobalStrings};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// let opts = XmlParseOptions::new().limits(exi::Limits::new().max_depth(2));
    /// let err = Document::parse_xml_opts(&strings, b"<a><b><c/></b></a>", &opts).err().unwrap();
    /// assert_eq!(err.kind(), exi::ErrorKind::Limit);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub const fn limits(mut self, l: crate::Limits) -> Self {
        self.limits = l;
        self
    }
}
