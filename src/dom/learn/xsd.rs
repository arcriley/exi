// src/dom/learn/xsd.rs
//
// XSD text of a learned schema
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Writes the plan as XML Schema documents.

use super::*;

impl Decls {
    /// The QName of a type in this document's text.
    fn type_name(&self, r: &TypeRef) -> String {
        match (r, &self.prefix) {
            (TypeRef::Builtin(b), _) => format!("xs:{b}"),
            (TypeRef::Named(n), Some(p)) => format!("{p}:{n}"),
            (TypeRef::Named(n), None) => n.clone(),
        }
    }

    pub(super) fn text(
        &self,
        prefixes: &BTreeMap<&str, &str>,
        locations: &BTreeMap<&str, &str>,
    ) -> String {
        let qref = |uri: &str, local: &str| -> String {
            if uri.is_empty() {
                local.to_string()
            } else {
                format!("{}:{local}", prefixes[uri])
            }
        };
        let mut out = String::from(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xs:schema xmlns:xs=\"http://www.w3.org/2001/XMLSchema\"",
        );
        for u in &self.refs {
            if !u.is_empty() && u != XML_NS {
                let _ = write!(
                    out,
                    " xmlns:{}=\"{}\"",
                    prefixes[u.as_str()],
                    esc(u)
                );
            }
        }
        if !self.ns.is_empty() {
            let _ = write!(out, " targetNamespace=\"{}\"", esc(&self.ns));
        }
        out.push_str(" elementFormDefault=\"qualified\">\n");
        for u in &self.refs {
            if *u == self.ns {
                continue;
            }
            let location = esc(locations[u.as_str()]);
            if u.is_empty() {
                let _ = writeln!(
                    out,
                    "  <xs:import schemaLocation=\"{location}\"/>"
                );
            } else {
                let _ = writeln!(
                    out,
                    "  <xs:import namespace=\"{}\" schemaLocation=\"{location}\"/>",
                    esc(u)
                );
            }
        }
        for t in &self.types {
            let facets: String = match &t.facets {
                Facets::Range(lo, hi) => format!(
                    "      <xs:minInclusive value=\"{lo}\"/>\n      <xs:maxInclusive value=\"{hi}\"/>\n"
                ),
                Facets::Enumeration(vs) => vs
                    .iter()
                    .map(|x| {
                        format!(
                            "      <xs:enumeration value=\"{}\"/>\n",
                            esc(x)
                        )
                    })
                    .collect(),
            };
            let _ = write!(
                out,
                "  <xs:simpleType name=\"{}\">\n    <xs:restriction base=\"xs:{}\">\n{facets}    </xs:restriction>\n  </xs:simpleType>\n",
                t.name, t.base
            );
        }
        for e in &self.elements {
            let _ = write!(out, "  <xs:element name=\"{}\"", esc(&e.local));
            let nillable = if e.nillable { " nillable=\"true\"" } else { "" };
            let (mixed, attrs, content) = match &e.body {
                Body::Simple(r) => {
                    let _ = writeln!(
                        out,
                        " type=\"{}\"{nillable}/>",
                        esc(&self.type_name(r))
                    );
                    continue;
                }
                Body::Complex { mixed, attrs, content } => {
                    (mixed, attrs, content)
                }
            };
            let _ = writeln!(out, "{nillable}>");
            if *mixed {
                out.push_str("    <xs:complexType mixed=\"true\">\n");
            } else {
                out.push_str("    <xs:complexType>\n");
            }
            let simple = matches!(content, ContentDecl::Simple(_));
            let ind = if simple { "        " } else { "      " };
            let mut attr_text = String::new();
            for a in attrs {
                let required =
                    if a.required { " use=\"required\"" } else { "" };
                let _ = match &a.ty {
                    Some(r) => writeln!(
                        attr_text,
                        "{ind}<xs:attribute name=\"{}\" type=\"{}\"{required}/>",
                        esc(&a.local),
                        esc(&self.type_name(r))
                    ),
                    None => writeln!(
                        attr_text,
                        "{ind}<xs:attribute ref=\"{}\"{required}/>",
                        esc(&qref(&a.uri, &a.local))
                    ),
                };
            }
            let (open, close, items, sequence) = match content {
                ContentDecl::Simple(r) => {
                    let _ = write!(
                        out,
                        "      <xs:simpleContent>\n        <xs:extension base=\"{}\">\n{attr_text}        </xs:extension>\n      </xs:simpleContent>\n",
                        esc(&self.type_name(r))
                    );
                    out.push_str("    </xs:complexType>\n  </xs:element>\n");
                    continue;
                }
                ContentDecl::Empty => ("", "", &[][..], false),
                ContentDecl::Sequence(items) => (
                    "      <xs:sequence>\n",
                    "      </xs:sequence>\n",
                    &items[..],
                    true,
                ),
                ContentDecl::Choice(items) => (
                    "      <xs:choice minOccurs=\"0\" maxOccurs=\"unbounded\">\n",
                    "      </xs:choice>\n",
                    &items[..],
                    false,
                ),
            };
            out.push_str(open);
            for c in items {
                let _ = write!(
                    out,
                    "        <xs:element ref=\"{}\"",
                    esc(&qref(&c.uri, &c.local))
                );
                if sequence && c.optional {
                    out.push_str(" minOccurs=\"0\"");
                }
                if sequence && c.repeats {
                    out.push_str(" maxOccurs=\"unbounded\"");
                }
                out.push_str("/>\n");
            }
            out.push_str(close);
            out.push_str(&attr_text);
            out.push_str("    </xs:complexType>\n  </xs:element>\n");
        }
        for (l, r) in &self.attributes {
            let _ = writeln!(
                out,
                "  <xs:attribute name=\"{}\" type=\"{}\"/>",
                esc(l),
                esc(&self.type_name(r))
            );
        }
        out.push_str("</xs:schema>\n");
        out
    }
}

/// Text for an attribute value in double quotes.
fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '"' => o.push_str("&quot;"),
            '\t' => o.push_str("&#9;"),
            '\n' => o.push_str("&#10;"),
            '\r' => o.push_str("&#13;"),
            c => o.push(c),
        }
    }
    o
}
