// src/writer/deviations.rs
//
// Counting deviations from the schema
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use alloc::string::String;
use alloc::vec::Vec;

#[cfg(doc)]
use super::WriterConfig;
use super::{DeviationKind, Deviations, Writer};
use crate::coding::Sink;
use crate::engine;
use crate::grammar::EventCode;
use crate::{Name, NameId};

impl Deviations {
    /// One more: names in Clark notation (`{uri}local`); `name` empty
    /// for text and ends.
    ///
    /// ```
    /// use exi::{DeviationKind, Deviations};
    /// let mut d = Deviations::default();
    /// d.add(DeviationKind::Text, "{urn:x}p", "");
    /// d.add(DeviationKind::Text, "{urn:x}p", "");
    /// d.add(DeviationKind::Element, "{urn:x}p", "{urn:x}b");
    /// assert_eq!(d.total(), 3);
    /// assert_eq!(d.iter().count(), 2);                         // two distinct deviations
    /// ```
    pub fn add(&mut self, kind: DeviationKind, element: &str, name: &str) {
        *self
            .counts
            .entry((kind, element.into(), name.into()))
            .or_insert(0) += 1;
    }
    /// Adds another set's counts.
    ///
    /// ```
    /// use exi::{DeviationKind, Deviations};
    /// let mut first = Deviations::default();
    /// first.add(DeviationKind::Attribute, "{}item", "{}extra");
    /// let second = first.clone();
    /// first.merge(&second);
    /// assert_eq!(first.total(), 2);
    /// assert_eq!(second.total(), 1);
    /// ```
    pub fn merge(&mut self, other: &Deviations) {
        for (k, n) in &other.counts {
            *self.counts.entry(k.clone()).or_insert(0) += n;
        }
    }
    /// Every count, most frequent first.
    ///
    /// ```
    /// use exi::{DeviationKind, Deviations};
    /// let mut d = Deviations::default();
    /// d.add(DeviationKind::Attribute, "{}p", "{}a");
    /// for _ in 0..3 { d.add(DeviationKind::Element, "{}p", "{}b"); }
    /// let all: Vec<_> = d.iter().collect();
    /// assert_eq!(all, [
    ///     (DeviationKind::Element, "{}p", "{}b", 3),
    ///     (DeviationKind::Attribute, "{}p", "{}a", 1),
    /// ]);
    /// ```
    pub fn iter(
        &self,
    ) -> impl Iterator<Item = (DeviationKind, &str, &str, u64)> + '_ {
        let mut v: Vec<_> = self
            .counts
            .iter()
            .map(|((k, e, n), c)| (*k, e.as_str(), n.as_str(), *c))
            .collect();
        v.sort_by(|a, b| {
            b.3.cmp(&a.3).then((a.0, a.1, a.2).cmp(&(b.0, b.1, b.2)))
        });
        v.into_iter()
    }
    /// All counts added up.
    ///
    /// ```
    /// use exi::{DeviationKind, Deviations};
    /// let mut d = Deviations::default();
    /// assert_eq!(d.total(), 0);
    /// d.add(DeviationKind::EarlyEnd, "{}p", "");
    /// d.add(DeviationKind::UntypedValue, "{}p", "{}n");
    /// assert_eq!(d.total(), 2);
    /// ```
    pub fn total(&self) -> u64 {
        self.counts.values().sum()
    }
}

impl<'g, S: Sink> Writer<'g, S> {
    /// What the schema did not declare, when counted
    /// ([`WriterConfig::count_deviations`]).
    ///
    /// ```
    /// use exi::{Coding, Options, Writer, WriterConfig};
    /// # use exi::{grammar::GrammarSet, strings::{GlobalConfig, GlobalStrings}};
    /// # let strings = GlobalStrings::new(GlobalConfig::new())?;
    /// # let set = GrammarSet::schemaless();
    /// # let grammars = set.attach(&strings)?;
    /// let byte = Options::builder().coding(Coding::ByteAligned).build()?;
    /// let w = Writer::new(Vec::new(), WriterConfig::new(byte.clone(), &grammars))?;
    /// assert!(w.deviations().is_none());                       // not counted
    /// let w = Writer::new(Vec::new(), WriterConfig::new(byte, &grammars).count_deviations(true))?;
    /// assert_eq!(w.deviations().unwrap().total(), 0);
    /// # Ok::<(), exi::Error>(())
    /// ```
    pub fn deviations(&self) -> Option<&Deviations> {
        self.deviations.as_ref()
    }

    /// The open element's name in Clark notation.
    fn clark(&self, id: NameId) -> String {
        alloc::format!(
            "{{{}}}{}",
            self.tables.uri_str(id.uri).unwrap_or(""),
            self.tables.local_str(id.uri, id.local).unwrap_or("")
        )
    }

    /// Counts a deviation in the open element, when counting: names
    /// matched by a wildcard or an added production; text and ends only
    /// through added productions.
    pub(super) fn deviated(
        &mut self,
        kind: DeviationKind,
        code: EventCode,
        name: Option<Name<'_>>,
    ) {
        if self.deviations.is_none() || self.st.schema.is_none() {
            return;
        }
        if matches!(
            kind,
            DeviationKind::Text
                | DeviationKind::EarlyEnd
                | DeviationKind::UntypedValue
        ) && !self.st.deviates(code)
        {
            return;
        }
        // Inside declared elements only: SVG and the like are left to
        // built-in grammars.
        let Some(f) = self.st.stack.last() else {
            return;
        };
        if !matches!(f.kind, engine::FrameKind::Informed { .. }) {
            return;
        }
        let el = self.clark(f.name);
        let n = name
            .map(|n| alloc::format!("{{{}}}{}", n.uri(), n.local_name()))
            .unwrap_or_default();
        if let Some(d) = &mut self.deviations {
            d.add(kind, &el, &n);
        }
    }
}
