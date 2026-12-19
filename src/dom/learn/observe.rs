// src/dom/learn/observe.rs
//
// Learning from one document
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Adds what one document shows to the counts.

use super::*;

impl Learner {
    /// The start of an element: its name, namespace declarations and
    /// attributes.
    pub(super) fn open(
        &mut self,
        doc: &Document<'_>,
        n: NodeId,
    ) -> Result<()> {
        let name = doc.name(n).ok_or_else(|| {
            Error::new(ErrorKind::State, "an element with no name")
        })?;
        let i = self.elem(name.uri(), name.local_name());
        self.elements[i].count += 1;
        match self.stack.last_mut() {
            Some(p) => match p.runs.last_mut() {
                Some((c, k)) if *c == i => *k += 1,
                _ => p.runs.push((i, 1)),
            },
            None => {
                if self.first_root.is_none() {
                    self.first_root = Some(name.uri().to_string());
                }
            }
        }
        if let Some(p) = name.prefix() {
            self.prefixes
                .entry(name.uri().to_string())
                .or_insert_with(|| p.to_string());
        }
        self.stack.push(Frame {
            elem: i,
            runs: Vec::new(),
            text: String::new(),
            text_nonws: false,
            nilled: false,
            attrs: Vec::new(),
        });
        for (prefix, uri) in doc.namespaces(n) {
            if let Some(p) = prefix.filter(|p| !p.is_empty()) {
                self.prefixes
                    .entry(uri.to_string())
                    .or_insert_with(|| p.to_string());
            }
        }
        for a in doc.attributes(n) {
            let name = doc.name(a).ok_or_else(|| {
                Error::new(ErrorKind::State, "an attribute with no name")
            })?;
            self.attribute(name.uri(), name.local_name(), &text_of(doc, a)?);
        }
        Ok(())
    }

    pub(super) fn attribute(&mut self, uri: &str, local: &str, text: &str) {
        let max_enum = self.max_enum;
        let Some(f) = self.stack.last_mut() else { return };
        if uri == XSI {
            if local == "nil"
                && matches!(lexical::parse_bool(text), Some((true, _)))
            {
                f.nilled = true;
                self.elements[f.elem].nillable = true;
            }
            return;
        }
        let e = &mut self.elements[f.elem];
        let ai = match e
            .attrs
            .iter()
            .position(|a| a.uri == uri && a.local == local)
        {
            Some(i) => i,
            None => {
                e.attrs.push(AttrStats {
                    uri: uri.into(),
                    local: local.into(),
                    ..AttrStats::default()
                });
                e.attrs.len() - 1
            }
        };
        if !f.attrs.contains(&ai) {
            f.attrs.push(ai);
            e.attrs[ai].count += 1;
        }
        if uri.is_empty() {
            e.attrs[ai].values.add(text, max_enum);
        } else {
            self.globals
                .entry((uri.into(), local.into()))
                .or_default()
                .add(text, max_enum);
        }
    }

    pub(super) fn characters(&mut self, text: &str) {
        if let Some(f) = self.stack.last_mut() {
            f.text_nonws |= !crate::dom::is_space(text);
            f.text.push_str(text);
        }
    }

    pub(super) fn elem(&mut self, uri: &str, local: &str) -> usize {
        if let Some(&i) =
            self.index.get(uri).and_then(|names| names.get(local))
        {
            return i;
        }
        self.elements.push(ElemStats {
            uri: uri.into(),
            local: local.into(),
            ..ElemStats::default()
        });
        let i = self.elements.len() - 1;
        self.index.entry(uri.into()).or_default().insert(local.into(), i);
        i
    }

    pub(super) fn end(&mut self) -> Result<()> {
        let f = self.stack.pop().ok_or_else(|| {
            Error::new(ErrorKind::State, "EndElement with no element open")
        })?;
        let max_enum = self.max_enum;
        let e = &mut self.elements[f.elem];
        if f.nilled {
            e.nilled += 1;
            return Ok(());
        }
        if f.runs.is_empty() {
            e.text.add(&f.text, max_enum);
            if f.text_nonws {
                e.text_seen = true;
            }
        } else {
            e.with_children += 1;
            if f.text_nonws {
                e.mixed = true;
            }
            let m = &mut e.model;
            let mut seen: BTreeSet<usize> = BTreeSet::new();
            let mut last = None;
            for &(c, n) in &f.runs {
                if !seen.insert(c) {
                    m.sequence = false;
                } else {
                    if let Some(b) = last {
                        m.before.insert((b, c));
                    }
                    last = Some(c);
                    if !m.present.contains_key(&c) {
                        m.names.push(c);
                    }
                }
                if n > 1 {
                    m.repeats.insert(c);
                }
            }
            for c in seen {
                *m.present.entry(c).or_insert(0) += 1;
            }
        }
        Ok(())
    }
}

/// The text of a text node or entity reference, or an attribute's
/// value.
pub(super) fn text_of<'d>(
    doc: &'d Document<'_>,
    n: NodeId,
) -> Result<Cow<'d, str>> {
    Ok(match doc.value(n) {
        Some(v) => match v.as_str() {
            Some(s) => Cow::Borrowed(s),
            None => Cow::Owned(crate::engine::lexical_string(&v)?),
        },
        None => Cow::Owned(doc.content(n)),
    })
}
