//! The parser of an `XMLReader`: feeds it and turns its events into
//! calls on the Python handlers.

use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::CStr;
use core::mem::ManuallyDrop;

use crate::grammar::{GrammarSet, Grammars};
use crate::strings::{GlobalConfig, GlobalStrings};
use crate::xml::{XmlConfig, XmlReader};
use crate::{OwnedEvent, OwnedValue, Step, Value};

use crate::python::value::{ExiPyErr, ExiPyVal, PyError, PyResult};

use super::Locator::LocatorState;
use super::SAXParseException;
use super::XMLReader::XMLReaderState;
use super::host::{HostRef, new_exception, notify, raise_obj};
use super::tag::{
    PendingStartTag, TagName, attributes, attributes_ns, or_none,
};

/// An XML reader with the strings and grammars it borrows.
pub(super) struct ParserEngine {
    strings: *mut GlobalStrings,
    grammar_set: *mut GrammarSet,
    grammars: *mut Grammars<'static>,
    reader: ManuallyDrop<XmlReader<'static, 4096>>,
    pending: Option<PendingStartTag>,
    /// The prefixes each open element declared.
    ns_stack: Vec<Vec<String>>,
}

impl ParserEngine {
    fn new() -> Option<Self> {
        let strings = GlobalStrings::new(GlobalConfig::new()).ok()?;
        let strings = Box::into_raw(Box::new(strings));
        let grammar_set = Box::into_raw(Box::new(GrammarSet::schemaless()));
        let Ok(grammars) = (unsafe { (*grammar_set).attach(&*strings) })
        else {
            unsafe {
                drop(Box::from_raw(grammar_set));
                drop(Box::from_raw(strings));
            }
            return None;
        };
        let grammars = Box::into_raw(Box::new(grammars));
        let config = XmlConfig::new().report_doctype(true);
        let reader = XmlReader::new(config, unsafe { &*grammars });
        Some(Self {
            strings,
            grammar_set,
            grammars,
            reader: ManuallyDrop::new(reader),
            pending: None,
            ns_stack: Vec::new(),
        })
    }
}

impl Drop for ParserEngine {
    fn drop(&mut self) {
        // Each borrows the next.
        unsafe {
            ManuallyDrop::drop(&mut self.reader);
            drop(Box::from_raw(self.grammars));
            drop(Box::from_raw(self.grammar_set));
            drop(Box::from_raw(self.strings));
        }
    }
}

fn lexical(v: &OwnedValue) -> String {
    match v.as_value() {
        Value::Str(s) => s.into(),
        other => {
            let mut buf = [0u8; 256];
            other.write_lexical(&mut buf).map_or("".into(), String::from)
        }
    }
}

/// Calls a handler method, if there is a handler. `args` makes the
/// arguments, which the call takes over.
fn send<const N: usize>(
    handler: &Option<HostRef>,
    method: &CStr,
    args: impl FnOnce() -> [ExiPyVal; N],
) -> PyResult<()> {
    match handler {
        Some(handler) => notify(handler, method, &args()),
        None => Ok(()),
    }
}

impl XMLReaderState {
    fn locator(&self, line: isize, column: isize) -> ExiPyVal {
        let (public_id, system_id) =
            (self.public_id.clone(), self.system_id.clone());
        LocatorState { line, column, public_id, system_id }.into_object()
    }

    /// Parses `data`, the last of the input if `eof`, and calls the
    /// handlers.
    pub(super) fn feed_bytes(
        &mut self,
        mut data: &[u8],
        eof: bool,
    ) -> PyResult<()> {
        if self.engine.is_none() {
            self.engine = ParserEngine::new();
        }
        if self.engine.is_none() {
            let msg = c"failed to allocate parser";
            return Err(PyError::new(ExiPyErr::MemoryError, msg));
        }
        loop {
            let engine = self.engine.as_mut().expect("reset in a handler");
            if !data.is_empty() {
                let n = engine.reader.feed(data);
                data = &data[n..];
            } else if eof {
                engine.reader.end_input();
            }
            // Owned, because a handler may use this reader.
            let event = match engine.reader.next() {
                Ok(Step::Event(event, _)) => event.to_owned(),
                Ok(Step::NeedInput) if data.is_empty() => return Ok(()),
                Ok(Step::NeedInput) => continue,
                Ok(Step::End) => return self.flush_pending(),
                Err(e) => return self.fatal_error(e),
            };
            self.dispatch(event)?;
        }
    }

    /// Passes a `SAXParseException` to the error handler, or raises it.
    fn fatal_error(&self, e: crate::Error) -> PyResult<()> {
        let at = e.position();
        let locator = self.locator(at.line as isize, at.column as isize);
        let exc = new_exception(
            &SAXParseException::TYPE_DEF,
            &[format!("{e}").into(), ExiPyVal::NONE, locator],
        )?;
        let Some(exc) = HostRef::from_val(&exc) else {
            return Err(PyError::new(ExiPyErr::SaxError, c"parse error"));
        };
        match &self.error_handler {
            Some(handler) => notify(handler, c"fatalError", &[exc.as_val()]),
            None => Err(raise_obj(exc.as_ptr())),
        }
    }

    /// Reports the start tag, now that its attributes are complete.
    fn flush_pending(&mut self) -> PyResult<()> {
        let Some(engine) = &mut self.engine else { return Ok(()) };
        let Some(tag) = engine.pending.take() else { return Ok(()) };
        engine.ns_stack.push(tag.prefixes);
        let handler = &self.content_handler;
        if handler.is_none() {
            return Ok(());
        }
        let qname = tag.name.qname.as_str();
        if !self.feature_namespaces {
            let attrs = attributes(&tag.attrs)?;
            return send(handler, c"startElement", || [qname.into(), attrs]);
        }
        let attrs = attributes_ns(&tag.attrs)?;
        let name = tag.name.expanded()?;
        let args = || [name.as_val(), qname.into(), attrs];
        send(handler, c"startElementNS", args)
    }

    fn pending(&mut self) -> Option<&mut PendingStartTag> {
        self.engine.as_mut()?.pending.as_mut()
    }

    fn dispatch(&mut self, event: OwnedEvent) -> PyResult<()> {
        // These belong to the start tag, or come before the first one.
        if !matches!(
            event,
            OwnedEvent::StartDocument
                | OwnedEvent::Namespace { .. }
                | OwnedEvent::Attribute(..)
                | OwnedEvent::Doctype { .. }
                | OwnedEvent::SelfContained
        ) {
            self.flush_pending()?;
        }
        let content = &self.content_handler;
        let lexical_handler = &self.lexical_handler;
        match event {
            OwnedEvent::StartDocument => {
                let locator = || [self.locator(1, 0)];
                send(content, c"setDocumentLocator", locator)?;
                send(&self.content_handler, c"startDocument", || [])
            }
            OwnedEvent::EndDocument => send(content, c"endDocument", || []),
            OwnedEvent::StartElement(name) => {
                if let Some(engine) = &mut self.engine {
                    engine.pending = Some(PendingStartTag {
                        name: TagName::new(name.as_name()),
                        prefixes: Vec::new(),
                        attrs: Vec::new(),
                    });
                }
                Ok(())
            }
            OwnedEvent::Namespace { prefix, uri, .. } => {
                self.namespace(&prefix, &uri)
            }
            OwnedEvent::Attribute(name, value) => {
                if let Some(tag) = self.pending() {
                    let name = TagName::new(name.as_name());
                    tag.attrs.push((name, lexical(&value)));
                }
                Ok(())
            }
            OwnedEvent::EndElement(name) => {
                self.end_element(&TagName::new(name.as_name()))
            }
            OwnedEvent::Characters(value) => {
                send(content, c"characters", || [lexical(&value).into()])
            }
            OwnedEvent::ProcessingInstruction { target, data } => {
                let args = || [(&*target).into(), (&*data).into()];
                send(content, c"processingInstruction", args)
            }
            OwnedEvent::Comment(text) => {
                send(lexical_handler, c"comment", || [(&*text).into()])
            }
            OwnedEvent::Doctype { name, public_id, system_id, .. } => {
                let args = || {
                    [(&*name).into(), or_none(&public_id), or_none(&system_id)]
                };
                send(lexical_handler, c"startDTD", args)?;
                send(&self.lexical_handler, c"endDTD", || [])
            }
            OwnedEvent::EntityReference(name) => {
                send(content, c"skippedEntity", || [(&*name).into()])
            }
            OwnedEvent::SelfContained => Ok(()),
        }
    }

    /// Reports a namespace declaration, as an attribute too unless only
    /// the namespace events were asked for.
    fn namespace(&mut self, prefix: &str, uri: &str) -> PyResult<()> {
        let namespaces = self.feature_namespaces;
        let as_attribute = !namespaces || self.feature_namespace_prefixes;
        if namespaces {
            let args = || [prefix.into(), uri.into()];
            send(&self.content_handler, c"startPrefixMapping", args)?;
        }
        let Some(tag) = self.pending() else { return Ok(()) };
        tag.prefixes.push(prefix.into());
        if as_attribute {
            let (local, qname) = match prefix {
                "" => ("xmlns", "xmlns".into()),
                prefix => (prefix, format!("xmlns:{prefix}")),
            };
            let uri_of_xmlns =
                if namespaces { "http://www.w3.org/2000/xmlns/" } else { "" };
            let (local, ns) = (local.into(), uri_of_xmlns.into());
            let name = TagName { uri: ns, local, qname };
            tag.attrs.push((name, uri.into()));
        }
        Ok(())
    }

    fn end_element(&mut self, name: &TagName) -> PyResult<()> {
        let prefixes = self.engine.as_mut().and_then(|e| e.ns_stack.pop());
        let handler = &self.content_handler;
        let qname = name.qname.as_str();
        if handler.is_none() {
            return Ok(());
        }
        if !self.feature_namespaces {
            return send(handler, c"endElement", || [qname.into()]);
        }
        let expanded = name.expanded()?;
        let args = || [expanded.as_val(), qname.into()];
        send(handler, c"endElementNS", args)?;
        for prefix in prefixes.iter().flatten().rev() {
            let args = || [prefix.as_str().into()];
            send(&self.content_handler, c"endPrefixMapping", args)?;
        }
        Ok(())
    }
}
