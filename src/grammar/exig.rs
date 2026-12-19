// src/grammar/exig.rs
//
// Schema-informed grammars stored as EXI
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! `.exig` grammar files: schema-informed grammars saved as EXI, and
//! loaded back without an XSD compiler. `EXIG.md` describes the format;
//! the vocabulary is `schemas/exig-1.xsd`.
//!
//! A grammar set from `GrammarSet::from_xsd` (feature `xsd`), from
//! [`GrammarBuilder`](crate::grammar::informed::GrammarBuilder) or from an `.exig` file is
//! the same in memory, and [`GrammarSet::to_exig`] writes any of them.
//! Loading with [`GrammarSet::from_exig`] gives grammars that code
//! every stream exactly as the originals do.
//!
//! ```
//! # #[cfg(feature = "xsd")] {
//! use exi::grammar::GrammarSet;
//! let xsd = br#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" targetNamespace="urn:s">
//!   <xs:element name="reading"><xs:complexType>
//!     <xs:sequence><xs:element name="temp" type="xs:int" form="qualified"/></xs:sequence>
//!     <xs:attribute name="unit" type="xs:string" use="required"/>
//!   </xs:complexType></xs:element>
//! </xs:schema>"#;
//! let compiled = GrammarSet::from_xsd(xsd)?;
//! let file = compiled.to_exig()?;
//! let loaded = GrammarSet::from_exig(&file)?;
//! assert_eq!(loaded.to_exig()?, file);                       // the same grammars
//! assert_eq!(loaded.stats(), compiled.stats());
//! assert_eq!(loaded.digest()?, compiled.digest()?);
//! assert!(compiled.digest()?.starts_with("sha256:"));
//! # }
//! # Ok::<(), exi::Error>(())
//! ```
//!
//! # The file
//!
//! An `.exig` file is an EXIG document (`schemas/exig-1.xsd`) encoded
//! schema-informed under the EXIG schema, strict, byte-aligned, with
//! the options in the header. Everything in the document is in a
//! canonical order (see the schema's comments), and the writer has one
//! way to write each event, so equal grammars give equal bytes.
//! [`GrammarSet::digest`], the SHA-256 of those bytes, is then a name
//! for the grammars that any implementation can compute, usable as an
//! EXI `schemaId`.
//!
//! Reading checks everything a stream relies on before the grammars are
//! used: every number refers to something that exists,
//! productions are in event-code order with no repeats, and facets fit
//! their representation. A file that fails any check is
//! `ErrorKind::Schema`.
//!
//! ```
//! use exi::grammar::GrammarSet;
//! assert_eq!(GrammarSet::from_exig(b"\x80").unwrap_err().kind(), exi::ErrorKind::Header);
//! // Schema-less grammars have nothing to save.
//! assert_eq!(GrammarSet::schemaless().to_exig().unwrap_err().kind(), exi::ErrorKind::Arg);
//! ```
//!
//! # The EXIG schema's own grammars
//!
//! Reading an `.exig` file needs the EXIG schema's grammars, so those
//! cannot come from a file. They are constant tables in this crate
//! ([`exig_grammars`]), generated from `schemas/exig-1.xsd` by this
//! crate's own XSD compiler. A test regenerates them and fails when the
//! committed tables differ; another checks the fixed point: the EXIG
//! schema's own `.exig`, decoded with the constant tables and written
//! again, is the same file.

mod decode;
mod doc;
mod encode;
mod model;
mod read;
mod rust;
mod shape;
mod walk;
mod write;

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::grammar::informed::{
    ElementId, IProd, IntegerRep, Prod, Representation, Schema, SimpleTypeId,
    TypeId, local_first, schema_err, simple_states,
};
use crate::grammar::{GrammarSet, Terminal};
use crate::header::Header;
use crate::reader::{Reader, ReaderConfig};
use crate::strings::{GlobalConfig, GlobalStrings};
use crate::tables::InitialEntries;
use crate::value::{BinaryKind, DateTimeKind, OwnedValue};
use crate::writer::{Writer, WriterConfig};
use crate::{
    Coding, Error, ErrorKind, EventSink, Limits, Options, OwnedEvent,
    OwnedName, Result, Step,
};

use doc::{
    AttrUse, DContent, DProd, DType, Doc, Names, PLAIN, bases, builtins,
    descendants, global_order,
};
pub(crate) use model::{Model, TypeModel};
use read::read_doc;
use rust::rust_of;
use shape::{Shape, expand, shape};
use walk::{Walk, state_order};
use write::write_doc;

/// The EXIG namespace (a placeholder until one is assigned).
///
/// ```
/// use exi::grammar::exig::{EXIG_NS, EXIG_SCHEMA};
/// assert!(EXIG_SCHEMA.contains(&format!("targetNamespace=\"{EXIG_NS}\"")));
/// ```
pub const EXIG_NS: &str = "urn:exig:draft-1";

/// The EXIG schema, `schemas/exig-1.xsd`.
///
/// ```
/// # #[cfg(feature = "xsd")] {
/// use exi::grammar::{GrammarSet, exig::{EXIG_SCHEMA, exig_grammars}};
/// let compiled = GrammarSet::from_xsd(EXIG_SCHEMA.as_bytes())?;
/// assert_eq!(compiled.digest()?, exig_grammars()?.digest()?);
/// # }
/// # Ok::<(), exi::Error>(())
/// ```
pub const EXIG_SCHEMA: &str = include_str!("../../schemas/exig-1.xsd");

/// The XML Schema namespace: its types are the built-in ones.
const XS: &str = "http://www.w3.org/2001/XMLSchema";

/// The EXIG schema's grammars, from the constant tables.
///
/// ```
/// use exi::grammar::exig::exig_grammars;
/// assert!(exig_grammars()?.is_schema_informed());
/// # Ok::<(), exi::Error>(())
/// ```
pub fn exig_grammars() -> Result<GrammarSet> {
    super::exig_tables::model().build()
}

#[cfg(feature = "std")]
fn with_exig<T>(f: impl FnOnce(&GrammarSet) -> Result<T>) -> Result<T> {
    static SET: std::sync::OnceLock<GrammarSet> = std::sync::OnceLock::new();
    if let Some(s) = SET.get() {
        return f(s);
    }
    let built = exig_grammars()?;
    f(SET.get_or_init(|| built))
}

#[cfg(not(feature = "std"))]
fn with_exig<T>(f: impl FnOnce(&GrammarSet) -> Result<T>) -> Result<T> {
    f(&exig_grammars()?)
}

fn exig_options() -> Options {
    Options::builder()
        .coding(Coding::ByteAligned)
        .strict(true)
        .build()
        .expect("valid options")
}

impl GrammarSet {
    /// This set as an `.exig` file. See the [module documentation](self).
    ///
    /// # Errors
    ///
    /// `ErrorKind::Arg` for schema-less grammars, which have nothing to
    /// save, and for xsi:type casts that do not follow one base per
    /// type.
    ///
    /// ```
    /// use exi::grammar::{GrammarSet, exig::exig_grammars};
    /// let bytes = exig_grammars()?.to_exig()?;
    /// assert_eq!(GrammarSet::from_exig(&bytes)?.to_exig()?, bytes);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn to_exig(&self) -> Result<Vec<u8>> {
        let d = Doc::from_model(&Model::from_set(self)?)?;
        with_exig(|g| write_doc(g, &d))
    }

    /// Reads an `.exig` file and checks it under default limits.
    ///
    /// ```
    /// use exi::grammar::GrammarSet;
    /// assert!(GrammarSet::from_exig(&[]).is_err());
    /// ```
    pub fn from_exig(exig: &[u8]) -> Result<GrammarSet> {
        Self::from_exig_with(exig, Limits::new())
    }

    /// [`from_exig`](Self::from_exig) under `limits`.
    ///
    /// ```
    /// use exi::{Limits, grammar::{GrammarSet, exig::exig_grammars}};
    /// let bytes = exig_grammars()?.to_exig()?;
    /// let set = GrammarSet::from_exig_with(&bytes, Limits::new())?;
    /// assert!(set.is_schema_informed());
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn from_exig_with(exig: &[u8], limits: Limits) -> Result<GrammarSet> {
        let d = with_exig(|g| read_doc(g, exig, limits))?;
        d.to_model()?.build()
    }

    /// `sha256:` and the 64 lowercase hex digits of the SHA-256 of [`to_exig`](Self::to_exig):
    /// a name for these grammars that is the same in every
    /// implementation of the format.
    ///
    /// ```
    /// use exi::grammar::exig::exig_grammars;
    /// let digest = exig_grammars()?.digest()?;
    /// assert_eq!(digest.strip_prefix("sha256:").unwrap().len(), 64);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn digest(&self) -> Result<String> {
        use sha2::{Digest, Sha256};
        let bytes = self.to_exig()?;
        let hash = Sha256::digest(&bytes);
        let mut out = String::with_capacity(71);
        out.push_str("sha256:");
        for b in hash {
            out.push(char::from_digit((b >> 4) as u32, 16).expect("hex"));
            out.push(char::from_digit((b & 15) as u32, 16).expect("hex"));
        }
        Ok(out)
    }
}

/// Validates an `.exig` file and emits a Rust expression of type
/// `exi::Result<GrammarSet>`. Write it to a file in a host build
/// script, then use `include!` in the target crate. The target only
/// needs the core `exi` dependency under that name, with no `exig`
/// feature.
///
/// The expression constructs the grammar once with the ordinary
/// builder. The target needs an allocator and can share the result
/// across streams.
///
/// ```
/// use exi::grammar::exig::compile_to_rust;
/// let bytes = include_bytes!(concat!(
///     env!("CARGO_MANIFEST_DIR"), "/fixtures/input/complex.exig"
/// ));
/// let source = compile_to_rust(bytes)?;
/// assert!(source.contains("::exi::grammar::GrammarSet::builder()"));
/// assert!(compile_to_rust(b"invalid").is_err());
/// # Ok::<(), exi::Error>(())
/// ```
pub fn compile_to_rust(exig: &[u8]) -> Result<String> {
    GrammarSet::from_exig(exig)?.to_rust()
}

impl GrammarSet {
    /// These grammars as the Rust expression [`compile_to_rust`] emits,
    /// for a set already in memory (from an XSD or a builder).
    ///
    /// # Errors
    ///
    /// As [`to_exig`](Self::to_exig): `ErrorKind::Arg` for schema-less
    /// grammars.
    ///
    /// ```
    /// use exi::grammar::{GrammarSet, exig::exig_grammars};
    /// let source = exig_grammars()?.to_rust()?;
    /// assert!(source.contains("::exi::grammar::GrammarSet::builder()"));
    /// assert!(GrammarSet::schemaless().to_rust().is_err());
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn to_rust(&self) -> Result<String> {
        rust_of(&Model::from_set(self)?)
    }
}

#[cfg(all(test, feature = "xsd", feature = "std"))]
mod tests {
    use alloc::vec;

    use super::read::{Node, type_of};
    use super::rust::render_tables;
    use super::*;

    include!("../../tests/support/cases.rs");

    fn rejects_reference(edit: impl FnOnce(&mut Doc), detail: &str) {
        let grammar = exig_grammars().unwrap();
        let bytes = include_bytes!("../../fixtures/input/complex.exig");
        let mut doc = read_doc(&grammar, bytes, Limits::new()).unwrap();
        edit(&mut doc);
        let wire = write_doc(&grammar, &doc).unwrap();
        let error = GrammarSet::from_exig(&wire).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Schema);
        assert!(error.detail().contains(detail), "{error}");
    }

    cases!(rejects_reference;
        missing_element_type(|d| d.elements[0].2 = u32::MAX, "type"),
        missing_element_name(|d| d.elements[0].1 = u32::MAX, "name number"),
        missing_element_uri(|d| d.elements[0].0 = u32::MAX, "name number"),
        missing_attribute_set(|d| {
            d.shared = None;
            d.types[0].attrs = Some((true, vec![]));
        }, "attribute set"),
        missing_base_type(|d| {
            let ty = d.types.iter_mut().find(|t| t.name.is_some()).unwrap();
            ty.base = Some(u32::MAX);
        }, "base"),
        missing_global_element(|d| {
            d.all_global = false;
            d.globals = vec![u32::MAX];
        }, "element declaration"),
    );

    #[test]
    fn attribute_set_must_be_zero() {
        let mut ty = Node {
            kids: vec![Node {
                name: "attributes".into(),
                attrs: vec![("set".into(), OwnedValue::Int(1))],
                ..Node::default()
            }],
            ..Node::default()
        };
        assert!(type_of(&ty).is_err());
        ty.kids[0].attrs[0].1 = OwnedValue::Int(0);
        assert_eq!(type_of(&ty).unwrap().attrs, Some((true, vec![])));
        ty.kids[0].attrs.clear();
        assert_eq!(type_of(&ty).unwrap().attrs, Some((false, vec![])));
    }

    /// The committed tables are the EXIG schema compiled by this crate.
    /// With EXIG_REGEN=1 the file is written instead.
    #[test]
    fn exig_tables_are_current() {
        let set = GrammarSet::from_xsd(EXIG_SCHEMA.as_bytes()).unwrap();
        let src = render_tables(&Model::from_set(&set).unwrap());
        let path =
            concat!(env!("CARGO_MANIFEST_DIR"), "/src/grammar/exig_tables.rs");
        if std::env::var("EXIG_REGEN").is_ok() {
            std::fs::write(path, &src).unwrap();
        }
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            src,
            "run with EXIG_REGEN=1 to regenerate"
        );
    }

    /// The fixed point: the EXIG schema's own .exig, read with the
    /// constant tables and written again, is the same file; and equals
    /// what compiling the schema gives.
    #[test]
    fn exig_schema_fixed_point() {
        let compiled = GrammarSet::from_xsd(EXIG_SCHEMA.as_bytes()).unwrap();
        let constant = exig_grammars().unwrap();
        let file = compiled.to_exig().unwrap();
        assert_eq!(constant.to_exig().unwrap(), file);
        let back = GrammarSet::from_exig(&file).unwrap();
        assert_eq!(back.to_exig().unwrap(), file);
        std::println!(
            "EXIG schema .exig: {} octets, {}",
            file.len(),
            back.digest().unwrap()
        );
    }
}
