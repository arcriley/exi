use alloc::string::String;
use core::ffi::CStr;

use crate::python::call::free;
use crate::python::ffi::{ExiPyMethodDef, ExiPyTypeDef};
use crate::python::value::{ExiPyErr, ExiPyVal, PyError, PyResult};

use super::host::HostRef;

static DOC: &CStr = c"InputSource(system_id=None)

Encapsulation of the information needed by the XMLReader to read entities.

>>> import io, exi.sax
>>> src = exi.sax.InputSource('file:///test.xml')
>>> src.getSystemId()
'file:///test.xml'
>>> src.setByteStream(io.BytesIO(b'<a/>'))
>>> src.getByteStream().read()
b'<a/>'
";

static SET_PUBLIC_DOC: &CStr = c"setPublicId(public_id)

Sets the public identifier of this InputSource.

>>> import exi.sax
>>> s = exi.sax.InputSource()
>>> s.setPublicId('-//W3C//DTD')
>>> s.getPublicId()
'-//W3C//DTD'
";

static GET_PUBLIC_DOC: &CStr = c"getPublicId()

Returns the public identifier of this InputSource.

>>> import exi.sax
>>> exi.sax.InputSource().getPublicId() is None
True
";

static SET_SYSTEM_DOC: &CStr = c"setSystemId(system_id)

Sets the system identifier of this InputSource.

>>> import exi.sax
>>> s = exi.sax.InputSource()
>>> s.setSystemId('a.xml')
>>> s.getSystemId()
'a.xml'
";

static GET_SYSTEM_DOC: &CStr = c"getSystemId()

Returns the system identifier of this InputSource.

>>> import exi.sax
>>> exi.sax.InputSource('a.xml').getSystemId()
'a.xml'
";

static SET_ENCODING_DOC: &CStr = c"setEncoding(encoding)

Sets the character encoding of this InputSource.

>>> import exi.sax
>>> s = exi.sax.InputSource()
>>> s.setEncoding('utf-8')
>>> s.getEncoding()
'utf-8'
";

static GET_ENCODING_DOC: &CStr = c"getEncoding()

Returns the character encoding of this InputSource.

>>> import exi.sax
>>> exi.sax.InputSource().getEncoding() is None
True
";

static SET_BYTE_DOC: &CStr = c"setByteStream(bytefile)

Set the byte stream (a Python file-like object) for this input source.

>>> import io, exi.sax
>>> s = exi.sax.InputSource()
>>> b = io.BytesIO(b'<a/>')
>>> s.setByteStream(b)
>>> s.getByteStream() is b
True
";

static GET_BYTE_DOC: &CStr = c"getByteStream()

Get the byte stream for this input source.

>>> import exi.sax
>>> exi.sax.InputSource().getByteStream() is None
True
";

static SET_CHAR_DOC: &CStr = c"setCharacterStream(charfile)

Set the character stream for this input source.

>>> import io, exi.sax
>>> s = exi.sax.InputSource()
>>> c = io.StringIO('<a/>')
>>> s.setCharacterStream(c)
>>> s.getCharacterStream() is c
True
";

static GET_CHAR_DOC: &CStr = c"getCharacterStream()

Get the character stream for this input source.

>>> import exi.sax
>>> exi.sax.InputSource().getCharacterStream() is None
True
";

#[derive(Default)]
pub struct InputSourceState {
    pub public_id: Option<String>,
    pub system_id: Option<String>,
    pub encoding: Option<String>,
    pub byte_stream: Option<HostRef>,
    pub char_stream: Option<HostRef>,
}

impl InputSourceState {
    pub fn into_object(self) -> ExiPyVal {
        ExiPyVal::object(self, &TYPE_DEF)
    }
}

/// Reads an argument that is a string or `None`.
fn string(arg: &ExiPyVal) -> PyResult<Option<String>> {
    let Some(arg) = arg.given() else { return Ok(None) };
    let Some(bytes) = arg.as_bytes() else {
        return Err(PyError::type_error(c"expected str or None"));
    };
    match core::str::from_utf8(bytes) {
        Ok(s) => Ok(Some(s.into())),
        Err(_) => Err(PyError::new(ExiPyErr::ValueError, c"invalid UTF-8")),
    }
}

fn new([system_id]: &[ExiPyVal; 1]) -> PyResult {
    let system_id = string(system_id)?;
    let state = InputSourceState { system_id, ..Default::default() };
    Ok(state.into_object())
}

type State = InputSourceState;

fn set_public_id(s: &mut State, [id]: &[ExiPyVal; 1]) -> PyResult<()> {
    s.public_id = string(id)?;
    Ok(())
}

fn set_system_id(s: &mut State, [id]: &[ExiPyVal; 1]) -> PyResult<()> {
    s.system_id = string(id)?;
    Ok(())
}

fn set_encoding(s: &mut State, [name]: &[ExiPyVal; 1]) -> PyResult<()> {
    s.encoding = string(name)?;
    Ok(())
}

static METHODS: &[ExiPyMethodDef] = methods! {
    "setPublicId"(1) => set_public_id, SET_PUBLIC_DOC;
    "getPublicId"(0) => |s: &State, _| s.public_id.clone(), GET_PUBLIC_DOC;
    "setSystemId"(1) => set_system_id, SET_SYSTEM_DOC;
    "getSystemId"(0) => |s: &State, _| s.system_id.clone(), GET_SYSTEM_DOC;
    "setEncoding"(1) => set_encoding, SET_ENCODING_DOC;
    "getEncoding"(0) => |s: &State, _| s.encoding.clone(), GET_ENCODING_DOC;
    "setByteStream"(1) => |s: &mut State, [stream]| {
        s.byte_stream = HostRef::from_val(stream)
    }, SET_BYTE_DOC;
    "getByteStream"(0) => |s: &State, _| s.byte_stream.clone(), GET_BYTE_DOC;
    "setCharacterStream"(1) => |s: &mut State, [stream]| {
        s.char_stream = HostRef::from_val(stream)
    }, SET_CHAR_DOC;
    "getCharacterStream"(0) => |s: &State, _| {
        s.char_stream.clone()
    }, GET_CHAR_DOC;
};

/// Type descriptor for `exi.sax.InputSource`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!("InputSource"["system_id"] => new),
    new_kw_names: keywords!("system_id"),
    free_fn: Some(free::<InputSourceState>),
    methods: METHODS.as_ptr(),
    ..ExiPyTypeDef::new(c"InputSource", c"exi.sax.InputSource", DOC)
};
