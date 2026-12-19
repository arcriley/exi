//! `toxml()` and `toprettyxml()`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::dom::{Document, NodeId, NodeKind};
use crate::xml::{PrefixPolicy, XmlWriter, XmlWriterConfig};

use crate::python::value::{ExiPyVal, PyError, PyResult};

use super::inner::{DomNodeHandle, qname_of};

/// A document or the subtree at `id` as XML text.
fn to_xml(doc: &Document<'static>, id: NodeId) -> crate::Result<String> {
    if doc.kind(id) == NodeKind::Document {
        return doc.to_xml();
    }
    let config = XmlWriterConfig::new()
        .prefixes(PrefixPolicy::FromEvents)
        .fragment(true);
    let mut w = XmlWriter::new(Vec::new(), config);
    crate::transcode(&mut doc.subtree_events(id), &mut w)?;
    Ok(String::from_utf8_lossy(&w.into_sink()).into_owned())
}

/// Writes indented XML as `xml.dom.minidom` does: text is written as it
/// is, and blank text between elements is left out.
struct Pretty<'a> {
    doc: &'a Document<'static>,
    indent: &'a str,
    newl: &'a str,
    out: String,
}

impl Pretty<'_> {
    fn declaration(&mut self, encoding: Option<&str>) {
        let encoding =
            encoding.map_or(String::new(), |e| format!(" encoding=\"{e}\""));
        self.out += "<?xml version=\"1.0\"";
        self.out += &encoding;
        self.out += " ?>";
        self.out += self.newl;
    }

    /// One line at `depth`.
    fn line(&mut self, depth: usize, parts: &[&str]) {
        self.out += &self.indent.repeat(depth);
        self.out.extend(parts.iter().copied());
        self.out += self.newl;
    }

    fn node(&mut self, id: NodeId, depth: usize) {
        let doc = self.doc;
        match doc.kind(id) {
            NodeKind::Document => {
                doc.children(id).for_each(|k| self.node(k, 0));
            }
            NodeKind::Element => self.element(id, depth),
            NodeKind::Text => self.line(depth, &[&doc.content(id)]),
            NodeKind::Comment => {
                self.line(depth, &["<!--", &doc.content(id), "-->"]);
            }
            NodeKind::ProcessingInstruction => {
                let data = doc.content(id);
                let space = if data.is_empty() { "" } else { " " };
                self.line(
                    depth,
                    &["<?", doc.node_name(id), space, &data, "?>"],
                );
            }
            _ => {}
        }
    }

    fn element(&mut self, id: NodeId, depth: usize) {
        let doc = self.doc;
        let name = qname_of(doc, id);
        let mut tag = format!("<{name}");
        for (prefix, uri) in doc.namespaces(id) {
            tag += &match prefix {
                Some(p) => format!(" xmlns:{p}=\"{uri}\""),
                None => format!(" xmlns=\"{uri}\""),
            };
        }
        for a in doc.attributes(id) {
            tag += &format!(" {}=\"{}\"", qname_of(doc, a), doc.content(a));
        }
        let kids: Vec<NodeId> = doc.children(id).collect();
        match kids[..] {
            [] => self.line(depth, &[&tag, "/>"]),
            [only] if doc.kind(only) == NodeKind::Text => {
                let text = doc.content(only);
                self.line(depth, &[&tag, ">", &text, "</", &name, ">"]);
            }
            _ => {
                self.line(depth, &[&tag, ">"]);
                for k in kids {
                    if doc.kind(k) != NodeKind::Text || !doc.is_blank(k) {
                        self.node(k, depth + 1);
                    }
                }
                self.line(depth, &["</", &name, ">"]);
            }
        }
    }
}

pub(super) fn toxml(
    h: &DomNodeHandle,
    [encoding]: &[ExiPyVal; 1],
) -> PyResult {
    let encoding = match encoding.given() {
        Some(v) if v.as_bytes().is_none() => {
            return Err(PyError::type_error(c"encoding must be str or None"));
        }
        v => v.and_then(ExiPyVal::as_utf8),
    };
    let xml = to_xml(&h.tree(), h.node)?;
    let Some(encoding) = encoding else {
        return Ok(xml.into());
    };
    let mut out = String::new();
    if h.kind() == NodeKind::Document {
        out = format!("<?xml version=\"1.0\" encoding=\"{encoding}\" ?>");
    }
    Ok(ExiPyVal::bytes((out + &xml).into_bytes()))
}

pub(super) fn toprettyxml(
    h: &DomNodeHandle,
    [indent, newl, encoding]: &[ExiPyVal; 3],
) -> ExiPyVal {
    let encoding = encoding.as_utf8();
    let doc = h.tree();
    let mut pretty = Pretty {
        doc: &doc,
        indent: indent.as_utf8().unwrap_or("\t"),
        newl: newl.as_utf8().unwrap_or("\n"),
        out: String::new(),
    };
    if doc.kind(h.node) == NodeKind::Document {
        pretty.declaration(encoding);
    }
    pretty.node(h.node, 0);
    match encoding {
        Some(_) => ExiPyVal::bytes(pretty.out.into_bytes()),
        None => pretty.out.into(),
    }
}
