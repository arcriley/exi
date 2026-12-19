use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::CStr;

use crate::coding::Sink;
use crate::xml::{PrefixPolicy, XmlWriter, XmlWriterConfig};
use crate::{Error, ErrorKind, EventSink, Name};

use crate::python::call::{free, ignore};
use crate::python::ffi::{ExiPyMethodDef, ExiPyTypeDef};
use crate::python::value::{ExiPyVal, PyError, PyResult};

use super::AttributesImpl::{self, AttributesState};
use super::ContentHandler;
use super::host::{
    HostRef, dict_foreach, get_stdout, has_attr, notify, tuple2_parts,
};

static DOC: &CStr = cr#"XMLGenerator(out=None, encoding='iso-8859-1', short_empty_elements=False)

SAX ContentHandler (and LexicalHandler) that writes XML events to a stream.

>>> import io, exi.sax
>>> buf = io.StringIO()
>>> g = exi.sax.XMLGenerator(buf, encoding='utf-8', short_empty_elements=True)
>>> g.startDocument()
>>> g.startElement('item', exi.sax.AttributesImpl({'id': '1'}))
>>> g.characters('hello')
>>> g.endElement('item')
>>> g.endDocument()
>>> buf.getvalue()
'<?xml version="1.0" encoding="utf-8"?>\n<item id="1">hello</item>'
"#;

static START_DOC_DOC: &CStr = c"startDocument()

Write the XML declaration.

>>> import io, exi.sax
>>> buf = io.StringIO()
>>> g = exi.sax.XMLGenerator(buf, encoding='utf-8')
>>> g.startDocument()
>>> buf.getvalue().startswith('<?xml ')
True
";

static END_DOC_DOC: &CStr = c"endDocument()

Finish writing the XML document and flush output.

>>> import io, exi.sax
>>> buf = io.StringIO()
>>> g = exi.sax.XMLGenerator(buf)
>>> g.startElement('a', exi.sax.AttributesImpl({}))
>>> g.endElement('a')
>>> g.endDocument()
>>> buf.getvalue()
'<a/>'
";

static START_PREFIX_DOC: &CStr = cr#"startPrefixMapping(prefix, uri)

Begin a namespace prefix mapping for the next element.

>>> import io, exi.sax
>>> buf = io.StringIO()
>>> g = exi.sax.XMLGenerator(buf)
>>> g.startPrefixMapping('p', 'urn:p')
>>> g.startElementNS(('urn:p', 'a'), 'p:a', exi.sax.AttributesNSImpl({}, {}))
>>> g.endElementNS(('urn:p', 'a'), 'p:a')
>>> g.endPrefixMapping('p')
>>> g.endDocument()
>>> buf.getvalue()
'<p:a xmlns:p="urn:p"/>'
"#;

static END_PREFIX_DOC: &CStr = c"endPrefixMapping(prefix)

End a namespace prefix mapping.

>>> import io, exi.sax
>>> g = exi.sax.XMLGenerator(io.StringIO())
>>> g.startPrefixMapping('p', 'urn:p')
>>> g.endPrefixMapping('p')
";

static START_ELEM_DOC: &CStr = cr#"startElement(name, attrs)

Write the start tag of an element.

>>> import io, exi.sax
>>> buf = io.StringIO()
>>> g = exi.sax.XMLGenerator(buf)
>>> g.startElement('tag', exi.sax.AttributesImpl({'k': 'v'}))
>>> g.endElement('tag')
>>> g.endDocument()
>>> buf.getvalue()
'<tag k="v"/>'
"#;

static END_ELEM_DOC: &CStr = c"endElement(name)

Write the end tag of an element.

>>> import io, exi.sax
>>> buf = io.StringIO()
>>> g = exi.sax.XMLGenerator(buf)
>>> g.startElement('tag', exi.sax.AttributesImpl({}))
>>> g.endElement('tag')
>>> g.endDocument()
>>> buf.getvalue()
'<tag/>'
";

static START_ELEM_NS_DOC: &CStr = c"startElementNS(name, qname, attrs)

Write the start tag of a namespace-qualified element.

>>> import io, exi.sax
>>> buf = io.StringIO()
>>> g = exi.sax.XMLGenerator(buf)
>>> g.startElementNS((None, 'tag'), 'tag', exi.sax.AttributesNSImpl({}, {}))
>>> g.endElementNS((None, 'tag'), 'tag')
>>> g.endDocument()
>>> buf.getvalue()
'<tag/>'
";

static END_ELEM_NS_DOC: &CStr = c"endElementNS(name, qname)

Write the end tag of a namespace-qualified element.

>>> import io, exi.sax
>>> buf = io.StringIO()
>>> g = exi.sax.XMLGenerator(buf)
>>> g.startElementNS((None, 'tag'), 'tag', exi.sax.AttributesNSImpl({}, {}))
>>> g.endElementNS((None, 'tag'), 'tag')
>>> g.endDocument()
>>> buf.getvalue()
'<tag/>'
";

static CHARS_DOC: &CStr = c"characters(content)

Write escaped character data.

>>> import io, exi.sax
>>> buf = io.StringIO()
>>> g = exi.sax.XMLGenerator(buf)
>>> g.startElement('p', exi.sax.AttributesImpl({}))
>>> g.characters('a < b & c')
>>> g.endElement('p')
>>> g.endDocument()
>>> buf.getvalue()
'<p>a &lt; b &amp; c</p>'
";

static IGNORABLE_WS_DOC: &CStr = c"ignorableWhitespace(whitespace)

Write ignorable whitespace.

>>> import io, exi.sax
>>> buf = io.StringIO()
>>> g = exi.sax.XMLGenerator(buf)
>>> g.startElement('p', exi.sax.AttributesImpl({}))
>>> g.ignorableWhitespace('  ')
>>> g.endElement('p')
>>> g.endDocument()
>>> buf.getvalue()
'<p>  </p>'
";

static PI_DOC: &CStr = c"processingInstruction(target, data)

Write a processing instruction.

>>> import io, exi.sax
>>> buf = io.StringIO()
>>> g = exi.sax.XMLGenerator(buf)
>>> g.processingInstruction('pi', 'val')
>>> g.startElement('a', exi.sax.AttributesImpl({}))
>>> g.endElement('a')
>>> g.endDocument()
>>> buf.getvalue()
'<?pi val?><a/>'
";

static COMMENT_DOC: &CStr = c"comment(content)

Write an XML comment.

>>> import io, exi.sax
>>> buf = io.StringIO()
>>> g = exi.sax.XMLGenerator(buf)
>>> g.comment(' note ')
>>> g.startElement('a', exi.sax.AttributesImpl({}))
>>> g.endElement('a')
>>> g.endDocument()
>>> buf.getvalue()
'<!-- note --><a/>'
";

/// Writes to a Python file object.
struct PyOutSink {
    out: HostRef,
    is_text: bool,
}

impl Sink for PyOutSink {
    fn write(&mut self, octets: &[u8]) -> crate::Result<()> {
        if octets.is_empty() {
            return Ok(());
        }
        let val = if self.is_text {
            core::str::from_utf8(octets)
                .map_err(|_| Error::new(ErrorKind::Io, "non-utf8 output"))?
                .into()
        } else {
            ExiPyVal::borrowed_bytes(octets)
        };
        notify(&self.out, c"write", &[val])
            .map_err(|_| Error::new(ErrorKind::Io, "write failed"))
    }
}

struct XMLGeneratorState {
    writer: XmlWriter<PyOutSink>,
    /// The same file as the writer's, for the XML declaration.
    out: PyOutSink,
    encoding: String,
    pending_ns: Vec<(String, String)>,
}

type State = XMLGeneratorState;

fn new([out, encoding, short_empty_elements]: &[ExiPyVal; 3]) -> PyResult {
    let out = match out.given() {
        Some(out) => HostRef::from_val(out).ok_or(PyError::type_error(
            c"XMLGenerator() expected a writable file-like object",
        ))?,
        None => get_stdout()?,
    };
    let encoding = encoding
        .opt_text(c"encoding must be a string")?
        .unwrap_or("iso-8859-1")
        .into();
    // Checked, then ignored: empty elements are always written short.
    short_empty_elements.flag(c"short_empty_elements must be a bool")?;
    let is_text = has_attr(out.as_ptr(), c"newlines");
    let writer = XmlWriter::new(
        PyOutSink { out: out.clone(), is_text },
        XmlWriterConfig::new().prefixes(PrefixPolicy::FromEvents),
    );
    let out = PyOutSink { out, is_text };
    let state = State { writer, out, encoding, pending_ns: Vec::new() };
    Ok(ExiPyVal::object(state, &TYPE_DEF))
}

/// Gives a failed write its message.
fn check<T>(result: crate::Result<T>, msg: &'static CStr) -> PyResult<()> {
    result.map(drop).map_err(|_| PyError::runtime(msg))
}

fn start_document(st: &mut State, _: &[ExiPyVal; 0]) -> PyResult<()> {
    let encoding = &st.encoding;
    let decl = format!("<?xml version=\"1.0\" encoding=\"{encoding}\"?>\n");
    check(st.out.write(decl.as_bytes()), c"failed to write to output")
}

fn start_prefix_mapping(
    st: &mut State,
    [prefix, uri]: &[ExiPyVal; 2],
) -> PyResult<()> {
    let prefix = prefix.opt_text(c"expected str prefix")?.unwrap_or("");
    let uri = uri.text(c"expected str uri")?;
    st.pending_ns.push((prefix.into(), uri.into()));
    Ok(())
}

/// The URI, local name and value of each attribute in a `dict`,
/// `AttributesImpl` or `AttributesNSImpl`.
fn read_attrs(attrs: &ExiPyVal) -> PyResult<Vec<[String; 3]>> {
    let dict = if attrs.has_handle(&AttributesImpl::TYPE_DEF) {
        Some(unsafe { &*attrs.ptr.cast::<AttributesState>() }.attrs.clone())
    } else {
        HostRef::from_val(attrs)
    };
    let Some(dict) = dict else {
        return Err(PyError::type_error(c"expected dict"));
    };
    let text = |v: &ExiPyVal| String::from(v.as_utf8().unwrap_or(""));
    let mut out = Vec::new();
    dict_foreach(&dict, |name, value| {
        if let Some((uri, local)) = tuple2_parts(name) {
            out.push([text(&uri), text(&local), text(value)]);
        } else if name.as_utf8().is_some() {
            out.push([String::new(), text(name), text(value)]);
        }
        true
    })?;
    Ok(out)
}

/// Writes a start tag with the pending namespaces.
fn start(
    st: &mut State,
    name: Name<'_>,
    attrs: &ExiPyVal,
    msg: &'static CStr,
) -> PyResult<()> {
    let attrs = read_attrs(attrs)?;
    let w = &mut st.writer;
    check(w.start_element(name), msg)?;
    for (prefix, uri) in st.pending_ns.drain(..) {
        check(w.namespace(&prefix, &uri), c"namespace() failed")?;
    }
    for [uri, local, value] in &attrs {
        let name = Name::new(uri, local);
        let written = w.attribute(name, value.as_str());
        check(written, c"failed to write attribute")?;
    }
    Ok(())
}

fn start_element(
    st: &mut State,
    [name, attrs]: &[ExiPyVal; 2],
) -> PyResult<()> {
    let name = name.text(c"expected str element name")?;
    start(st, Name::local(name), attrs, c"startElement() failed")
}

fn start_element_ns(
    st: &mut State,
    [name, qname, attrs]: &[ExiPyVal; 3],
) -> PyResult<()> {
    let Some((uri, local)) = tuple2_parts(name) else {
        let msg = c"expected (uri, localname) tuple";
        return Err(PyError::type_error(msg));
    };
    let (uri, local) = (uri.as_utf8(), local.as_utf8());
    let mut name = Name::new(uri.unwrap_or(""), local.unwrap_or(""));
    if let Some((prefix, _)) = qname.as_utf8().and_then(|q| q.split_once(':'))
    {
        name = name.with_prefix(prefix);
    }
    start(st, name, attrs, c"startElementNS() failed")
}

fn characters(st: &mut State, [text]: &[ExiPyVal; 1]) -> PyResult<()> {
    let text = text.text(c"expected str content")?;
    check(st.writer.text(text), c"characters() failed")
}

fn processing_instruction(
    st: &mut State,
    [target, data]: &[ExiPyVal; 2],
) -> PyResult<()> {
    let target = target.text(c"expected str target")?;
    let data = data.text(c"expected str data")?;
    check(
        st.writer.processing_instruction(target, data),
        c"processingInstruction() failed",
    )
}

fn comment(st: &mut State, [text]: &[ExiPyVal; 1]) -> PyResult<()> {
    let text = text.text(c"expected str comment")?;
    check(st.writer.comment(text), c"comment() failed")
}

static METHODS: &[ExiPyMethodDef] = methods! {
    "startDocument"(0) => start_document, START_DOC_DOC;
    "endDocument"(0) => |st: &mut State, _| {
        check(st.writer.end_document(), c"endDocument() failed")
    }, END_DOC_DOC;
    "startPrefixMapping"(2) => start_prefix_mapping, START_PREFIX_DOC;
    "endPrefixMapping"(1) => ignore, END_PREFIX_DOC;
    "startElement"(2) => start_element, START_ELEM_DOC;
    "endElement"(1) => |st: &mut State, _| {
        check(st.writer.end_element(), c"endElement() failed")
    }, END_ELEM_DOC;
    "startElementNS"(3) => start_element_ns, START_ELEM_NS_DOC;
    "endElementNS"(2) => |st: &mut State, _| {
        check(st.writer.end_element(), c"endElementNS() failed")
    }, END_ELEM_NS_DOC;
    "characters"(1) => characters, CHARS_DOC;
    "ignorableWhitespace"(1) => characters, IGNORABLE_WS_DOC;
    "processingInstruction"(2) => processing_instruction, PI_DOC;
    "comment"(1) => comment, COMMENT_DOC;
};

/// Type descriptor for `exi.sax.XMLGenerator`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!(
        "XMLGenerator"["out", "encoding", "short_empty_elements"] => new
    ),
    new_kw_names: keywords!("out", "encoding", "short_empty_elements"),
    free_fn: Some(free::<XMLGeneratorState>),
    methods: METHODS.as_ptr(),
    base_type: &ContentHandler::TYPE_DEF,
    ..ExiPyTypeDef::new(c"XMLGenerator", c"exi.sax.XMLGenerator", DOC)
};
