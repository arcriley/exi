// src/writer/canonical.rs
//
// Canonical EXI text and xml:space handling
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use alloc::string::String;

use super::Writer;
use crate::coding::Sink;
use crate::engine;
use crate::{Event, Preserve, Result, Value};

pub(super) struct CanonicalElement {
    has_child: bool,
    preserve_space: bool,
}

/// Canonical EXI: character data waiting for the next event. One value
/// stays as given (a typed value keeps all it holds); runs that merge
/// are text.
pub(super) enum CText {
    Text(String),
    Value(crate::OwnedValue),
}

impl<'g, S: Sink> Writer<'g, S> {
    pub(super) fn handle(&mut self, ev: &Event<'_>) -> Result<()> {
        if !self.cfg.canonical {
            return self.handle_event(ev);
        }
        // Canonical EXI: text waits, so that runs merge and whitespace
        // can be judged.
        match ev {
            Event::Characters(v) => {
                self.ctext = Some(match self.ctext.take() {
                    None if matches!(v, Value::Str(_)) => {
                        CText::Text(engine::lexical_string(v)?)
                    }
                    None => CText::Value(v.to_owned()),
                    Some(CText::Text(mut s)) => {
                        s.push_str(&engine::lexical_string(v)?);
                        CText::Text(s)
                    }
                    Some(CText::Value(o)) => {
                        let mut s = engine::lexical_string(&o.as_value())?;
                        s.push_str(&engine::lexical_string(v)?);
                        CText::Text(s)
                    }
                });
                return Ok(());
            }
            // A comment or PI the options leave out is not there: text
            // around it is one.
            Event::Comment(_)
                if !self
                    .cfg
                    .options
                    .preserve()
                    .contains(Preserve::COMMENTS) =>
            {
                return Ok(());
            }
            Event::ProcessingInstruction { .. }
                if !self.cfg.options.preserve().contains(Preserve::PIS) =>
            {
                return Ok(());
            }
            _ => self.flush_text(ev)?,
        }
        match ev {
            Event::StartElement(_) => {
                let preserve_space =
                    self.canonical_elements.last_mut().is_some_and(|parent| {
                        parent.has_child = true;
                        parent.preserve_space
                    });
                self.handle_event(ev)?;
                self.canonical_elements.push(CanonicalElement {
                    has_child: false,
                    preserve_space,
                });
                Ok(())
            }
            Event::Attribute(n, v)
                if n.is("http://www.w3.org/XML/1998/namespace", "space") =>
            {
                let preserve = engine::lexical_string(v)? == "preserve";
                self.handle_event(ev)?;
                if let Some(element) = self.canonical_elements.last_mut() {
                    element.preserve_space = preserve;
                }
                Ok(())
            }
            Event::EndElement(_) => {
                self.handle_event(ev)?;
                self.canonical_elements.pop();
                Ok(())
            }
            _ => self.handle_event(ev),
        }
    }

    /// Canonical EXI: writes the waiting text before `next`, unless it
    /// is empty, or only whitespace in element content (C14N §4.3).
    pub(super) fn flush_text(&mut self, next: &Event<'_>) -> Result<()> {
        let t = match self.ctext.take() {
            None => return Ok(()),
            Some(CText::Value(o)) => {
                return self.handle_event(&Event::Characters(o.as_value()));
            }
            Some(CText::Text(t)) => t,
        };
        if t.is_empty() {
            return Ok(());
        }
        let blank = t.chars().all(|c| matches!(c, ' ' | '\t' | '\n' | '\r'));
        let element = self.canonical_elements.last();
        if blank && !element.is_some_and(|e| e.preserve_space) {
            let element_content =
                matches!(next, Event::StartElement(_))
                    || element.is_some_and(|e| e.has_child);
            if element_content {
                return Ok(());
            }
        }
        self.handle_event(&Event::Characters(Value::Str(&t)))
    }
}
