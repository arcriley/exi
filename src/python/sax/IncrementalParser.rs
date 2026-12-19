use core::ffi::CStr;

use crate::python::call::free;
use crate::python::ffi::{ExiPyMethodDef, ExiPyTypeDef};
use crate::python::value::{ExiPyVal, PyError, PyResult};

use super::XMLReader::{self, XMLReaderState};

static DOC: &CStr = c"IncrementalParser(bufsize=65536)

Incremental XML parser that processes chunks fed via feed() and close().

>>> import exi.sax
>>> class H(exi.sax.ContentHandler):
...     def __init__(self):
...         self.text = []
...     def characters(self, s):
...         self.text.append(s)
>>> p = exi.sax.IncrementalParser()
>>> h = H()
>>> p.setContentHandler(h)
>>> p.feed(b'<msg>hel')
>>> p.feed(b'lo</msg>')
>>> p.close()
>>> ''.join(h.text)
'hello'
";

static FEED_DOC: &CStr = c"feed(data)

Feed a chunk of XML data (str or bytes) to the parser.

>>> import exi.sax
>>> p = exi.sax.IncrementalParser()
>>> p.feed('<a/>')
>>> p.close()
";

static CLOSE_DOC: &CStr = c"close()

Signal end-of-input, flush remaining events, and reset the parser.

>>> import exi.sax
>>> p = exi.sax.IncrementalParser()
>>> p.feed('<root/>')
>>> p.close()
";

static RESET_DOC: &CStr = c"reset()

Reset the parser so it can parse a new document.

>>> import exi.sax
>>> p = exi.sax.IncrementalParser()
>>> p.feed('<a/>')
>>> p.reset()
>>> p.feed('<b/>')
>>> p.close()
";

/// `bufsize` is checked, then ignored: input is parsed as it arrives.
fn new([bufsize]: &[ExiPyVal; 1]) -> PyResult {
    if let Some(bufsize) = bufsize.set() {
        bufsize.integer(c"bufsize must be an int")?;
    }
    Ok(ExiPyVal::object(XMLReaderState::default(), &TYPE_DEF))
}

fn feed(reader: &mut XMLReaderState, [data]: &[ExiPyVal; 1]) -> PyResult<()> {
    let Some(bytes) = data.as_bytes() else {
        return Err(PyError::type_error(c"feed() expects str or bytes"));
    };
    reader.feed_bytes(bytes, false)
}

static METHODS: &[ExiPyMethodDef] = methods! {
    "feed"(1) => feed, FEED_DOC;
    "close"(0) => |r: &mut XMLReaderState, _| r.finish(&[]), CLOSE_DOC;
    "reset"(0) => |r: &mut XMLReaderState, _| r.reset_engine(), RESET_DOC;
};

/// Type descriptor for `exi.sax.IncrementalParser`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!("IncrementalParser"["bufsize"] => new),
    new_kw_names: keywords!("bufsize"),
    free_fn: Some(free::<XMLReaderState>),
    base_type: &XMLReader::TYPE_DEF,
    methods: METHODS.as_ptr(),
    ..ExiPyTypeDef::new(
        c"IncrementalParser",
        c"exi.sax.IncrementalParser",
        DOC,
    )
};
