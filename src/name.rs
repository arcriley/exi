// src/name.rs
//
// Names of elements and attributes
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! # Identity
//!
//! A name is a namespace URI and a local name. Two names are equal when
//! both match; the prefix plays no part. A name in no namespace has the
//! empty string `""` as its URI, and an unprefixed attribute is in no
//! namespace.
//!
//! # Three forms
//!
//! | Form | Holds | Compared | Valid for |
//! |---|---|---|---|
//! | [`Name`] | borrowed strings, plus the two id forms when known | by `(uri, local)` | the borrow |
//! | [`NameId`] | the name's numbers in one session's string tables | as integers | one stream (see below) |
//! | [`GlobalName`] | the name's ids in the global tables | as integers | while the strings are referenced |
//!
//! A `NameId` names the same name for the whole stream, because name
//! partitions only grow. Inside a self-contained element the tables
//! restart from their initial entries, so a `NameId` reported there
//! means something else outside it; the reader reports `id: None`
//! inside self-contained elements for names that are not initial
//! entries.
//!
//! A `GlobalName` compares names across every stream that shares one
//! [`GlobalStrings`](crate::strings::GlobalStrings). The reader sets it on every name it
//! reports.

use alloc::boxed::Box;

use crate::strings::{LocalId, UriId};
use crate::{Error, ErrorKind, Result};

/// A name as the numbers one session gives it: `uri` is its number in
/// the session's URI partition, `local` its number in that URI's
/// local-name partition. Both come from the session string table.
///
/// Meaningful only in the session that produced it: two sessions can
/// give different numbers to the same name, and the same numbers to
/// different names. Names declared by a schema are initial entries, so
/// they have the same `NameId` in every session that uses the same grammars ([`GrammarSet::name_id`](crate::grammar::GrammarSet::name_id)).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NameId {
    pub uri: u32,
    pub local: u32,
}

/// A name as ids in the global tables: equal across every session
/// sharing those tables.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GlobalName {
    pub uri: UriId,
    pub local: LocalId,
}

/// A borrowed name.
///
/// ```
/// use exi::Name;
/// let a = Name::new("http://www.w3.org/2000/svg", "g");
/// let b = Name::new("http://www.w3.org/2000/svg", "g").with_prefix("svg");
/// assert_eq!(a, b);                                  // the prefix is not part of identity
/// assert_eq!(b.prefix(), Some("svg"));
/// assert!(a.is("http://www.w3.org/2000/svg", "g"));
/// assert_ne!(a, Name::local("g"));                   // different URI
/// assert_eq!(Name::local("g").uri(), "");            // no namespace
/// assert_eq!((a.id(), a.global()), (None, None));    // only names from a session carry ids
/// ```
#[derive(Copy, Clone, Debug)]
pub struct Name<'a> {
    uri: &'a str,
    local: &'a str,
    prefix: Option<&'a str>,
    id: Option<NameId>,
    global: Option<GlobalName>,
    /// Address of the `GlobalStrings` that owns `global` (0 when unknown).
    #[cfg_attr(not(feature = "dom"), allow(dead_code))]
    pool: usize,
}

impl<'a> Name<'a> {
    /// Creates a name from a namespace URI and a local name.
    ///
    /// ```
    /// use exi::Name;
    /// assert!(Name::new("urn:example", "note").is("urn:example", "note"));
    /// ```
    pub const fn new(uri: &'a str, local: &'a str) -> Self {
        Name { uri, local, prefix: None, id: None, global: None, pool: 0 }
    }
    /// A name in no namespace.
    ///
    /// ```
    /// use exi::Name;
    /// assert_eq!(Name::local("note").uri(), "");
    /// ```
    pub const fn local(local: &'a str) -> Self {
        Name { uri: "", local, prefix: None, id: None, global: None, pool: 0 }
    }
    /// Attaches a prefix to the name.
    ///
    /// ```
    /// use exi::Name;
    /// assert_eq!(Name::new("urn:example", "note").with_prefix("n").prefix(), Some("n"));
    /// ```
    pub const fn with_prefix(self, prefix: &'a str) -> Self {
        Name { prefix: Some(prefix), ..self }
    }
    /// Used by readers to attach the ids they know.
    ///
    /// ```
    /// use exi::name::{Name, NameId};
    /// let id = NameId { uri: 1, local: 2 };
    /// assert_eq!(Name::local("note").with_ids(Some(id), None).id(), Some(id));
    /// ```
    pub const fn with_ids(
        self,
        id: Option<NameId>,
        global: Option<GlobalName>,
    ) -> Self {
        Name { id, global, pool: 0, ..self }
    }
    /// Tags `global` with the `GlobalStrings` pool it belongs to so sinks
    /// sharing that pool can retain ids without re-hashing.
    pub(crate) fn with_pool(
        self,
        pool: &crate::strings::GlobalStrings,
    ) -> Self {
        Name { pool: pool as *const _ as usize, ..self }
    }
    /// Returns `global` only when it belongs to `pool`.
    #[cfg(feature = "dom")]
    pub(crate) fn global_for(
        &self,
        pool: &crate::strings::GlobalStrings,
    ) -> Option<GlobalName> {
        if self.pool == (pool as *const _ as usize) {
            self.global
        } else {
            None
        }
    }
    /// Returns the namespace URI, or the empty string for no namespace.
    ///
    /// ```
    /// use exi::Name;
    /// assert_eq!(Name::new("urn:example", "note").uri(), "urn:example");
    /// ```
    pub const fn uri(&self) -> &'a str {
        self.uri
    }
    /// Returns the local part of the name.
    ///
    /// ```
    /// use exi::Name;
    /// assert_eq!(Name::new("urn:example", "note").local_name(), "note");
    /// ```
    pub const fn local_name(&self) -> &'a str {
        self.local
    }
    /// Returns the prefix when one is attached.
    ///
    /// ```
    /// use exi::Name;
    /// assert_eq!(Name::local("note").prefix(), None);
    /// ```
    pub const fn prefix(&self) -> Option<&'a str> {
        self.prefix
    }
    /// Returns the session name ID when one is attached.
    ///
    /// ```
    /// use exi::Name;
    /// assert_eq!(Name::local("note").id(), None);
    /// ```
    pub const fn id(&self) -> Option<NameId> {
        self.id
    }
    /// Returns the global name ID when one is attached.
    ///
    /// ```
    /// use exi::Name;
    /// assert_eq!(Name::local("note").global(), None);
    /// ```
    pub const fn global(&self) -> Option<GlobalName> {
        self.global
    }
    /// Tests whether the URI and local name match.
    ///
    /// ```
    /// use exi::Name;
    /// assert!(Name::new("urn:example", "note").is("urn:example", "note"));
    /// ```
    pub fn is(&self, uri: &str, local: &str) -> bool {
        self.uri == uri && self.local == local
    }
    /// Copies the name text and prefix into an owned name.
    ///
    /// ```
    /// use exi::Name;
    /// assert_eq!(Name::local("note").to_owned().as_name(), Name::local("note"));
    /// ```
    pub fn to_owned(&self) -> OwnedName {
        OwnedName {
            uri: self.uri.into(),
            local: self.local.into(),
            prefix: self.prefix.map(Into::into),
        }
    }
}

/// Compares `(uri, local)` only.
impl PartialEq for Name<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.uri == other.uri && self.local == other.local
    }
}
impl Eq for Name<'_> {}

/// A name that owns its strings.
///
/// [`parse_clark`](OwnedName::parse_clark) reads James Clark's notation: `"{uri}local"`, or
/// `"local"` for no namespace.
///
/// ```
/// use exi::OwnedName;
/// let n = OwnedName::parse_clark("{urn:example}note")?;
/// assert!(n.as_name().is("urn:example", "note"));
/// assert!(OwnedName::parse_clark("note")?.as_name().is("", "note"));
/// assert!(OwnedName::parse_clark("{}note")?.as_name().is("", "note"));   // empty URI: no namespace
/// for bad in ["", "{urn:x", "{urn:x}", "a{b}c", "{a}b}c"] {
///     assert_eq!(OwnedName::parse_clark(bad).unwrap_err().kind(), exi::ErrorKind::Arg, "{bad}");
/// }
/// # Ok::<(), exi::Error>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct OwnedName {
    pub(crate) uri: Box<str>,
    pub(crate) local: Box<str>,
    pub(crate) prefix: Option<Box<str>>,
}

impl OwnedName {
    /// Copies the URI and local name into an owned name.
    ///
    /// ```
    /// use exi::{Name, OwnedName};
    /// assert_eq!(OwnedName::new("", "note").as_name(), Name::local("note"));
    /// ```
    pub fn new(uri: &str, local: &str) -> Self {
        OwnedName { uri: uri.into(), local: local.into(), prefix: None }
    }
    /// Copies and attaches a prefix.
    ///
    /// ```
    /// use exi::{Name, OwnedName};
    /// assert_eq!(OwnedName::new("urn:example", "note").with_prefix("n").as_name().prefix(), Some("n"));
    /// ```
    pub fn with_prefix(self, prefix: &str) -> Self {
        OwnedName { prefix: Some(prefix.into()), ..self }
    }
    /// Parses a name in `{uri}local` notation.
    ///
    /// ```
    /// use exi::{Name, OwnedName};
    /// let name = OwnedName::parse_clark("{urn:example}note")?;
    /// assert_eq!(name.as_name(), Name::new("urn:example", "note"));
    /// # Ok::<(), exi::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// `ErrorKind::Arg` when the local name is empty, a `{` is not
    /// closed, or `{` or `}` appears in the local name.
    pub fn parse_clark(s: &str) -> Result<Self> {
        let bad =
            || Error::new(ErrorKind::Arg, "not a name in Clark notation");
        let (uri, local) = match s.strip_prefix('{') {
            Some(rest) => {
                let end = rest.find('}').ok_or_else(bad)?;
                (&rest[..end], &rest[end + 1..])
            }
            None => ("", s),
        };
        if local.is_empty() || local.contains(['{', '}']) {
            return Err(bad());
        }
        Ok(OwnedName::new(uri, local))
    }
    /// Borrows the name text and prefix.
    ///
    /// ```
    /// use exi::{Name, OwnedName};
    /// assert_eq!(OwnedName::new("urn:example", "note").as_name(), Name::new("urn:example", "note"));
    /// ```
    pub fn as_name(&self) -> Name<'_> {
        let n = Name::new(&self.uri, &self.local);
        match &self.prefix {
            Some(p) => n.with_prefix(p),
            None => n,
        }
    }
}

mod sealed {
    pub trait Sealed {}
}

/// Anything usable as a name in writer calls. Sealed. Implemented for
/// [`Name`], `&OwnedName`, `&str` (a local name in no namespace) and
/// `(&str, &str)` as `(uri, local)`.
///
/// ```
/// use exi::{AsName, Name, OwnedName};
/// assert_eq!("note".as_name(), Name::local("note"));
/// assert_eq!(("urn:x", "note").as_name(), Name::new("urn:x", "note"));
/// let owned = OwnedName::new("urn:x", "note");
/// assert_eq!((&owned).as_name(), Name::new("urn:x", "note"));
/// ```
pub trait AsName: sealed::Sealed {
    /// Returns the name represented by this value.
    ///
    /// ```
    /// use exi::{AsName, Name};
    /// assert_eq!(("urn:example", "note").as_name(), Name::new("urn:example", "note"));
    /// ```
    fn as_name(&self) -> Name<'_>;
}

impl sealed::Sealed for Name<'_> {}
impl sealed::Sealed for &OwnedName {}
impl sealed::Sealed for &str {}
impl sealed::Sealed for (&str, &str) {}

impl AsName for Name<'_> {
    fn as_name(&self) -> Name<'_> {
        *self
    }
}
impl AsName for &OwnedName {
    fn as_name(&self) -> Name<'_> {
        OwnedName::as_name(self)
    }
}
impl AsName for &str {
    fn as_name(&self) -> Name<'_> {
        Name::local(self)
    }
}
impl AsName for (&str, &str) {
    fn as_name(&self) -> Name<'_> {
        Name::new(self.0, self.1)
    }
}
