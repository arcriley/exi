use core::ffi::CStr;

use crate::python::call::free;
use crate::python::ffi::{ExiPyMethodDef, ExiPyTypeDef};
use crate::python::value::{ExiPyErr, ExiPyVal, PyError, PyResult};

use super::AttributesImpl::{
    self, ATTRS, AttributesState, contains, copy, get_item, length,
};
use super::host::{HostRef, call_method, dict_foreach};

static DOC: &CStr = c"AttributesNSImpl(attrs, qnames)

Namespace-aware implementation of the SAX Attributes interface.

>>> import exi.sax
>>> a = exi.sax.AttributesNSImpl({('urn:x', 'id'): '1'}, {('urn:x', 'id'): 'x:id'})
>>> a[('urn:x', 'id')]
'1'
>>> a.getValueByQName('x:id')
'1'
>>> a.getNameByQName('x:id')
('urn:x', 'id')
";

static GET_VALUE_QNAME_DOC: &CStr = c"getValueByQName(name)

Return the value for a qualified XML name.

>>> import exi.sax
>>> a = exi.sax.AttributesNSImpl({(None, 'id'): '42'}, {(None, 'id'): 'id'})
>>> a.getValueByQName('id')
'42'
";

static GET_NAME_QNAME_DOC: &CStr = c"getNameByQName(name)

Return the (namespace, localname) pair for a qualified XML name.

>>> import exi.sax
>>> a = exi.sax.AttributesNSImpl({('urn:x', 'a'): '1'}, {('urn:x', 'a'): 'x:a'})
>>> a.getNameByQName('x:a')
('urn:x', 'a')
";

static GET_QNAME_NAME_DOC: &CStr = c"getQNameByName(name)

Return the qualified XML name for a (namespace, localname) pair.

>>> import exi.sax
>>> a = exi.sax.AttributesNSImpl({('urn:x', 'a'): '1'}, {('urn:x', 'a'): 'x:a'})
>>> a.getQNameByName(('urn:x', 'a'))
'x:a'
";

static GET_QNAMES_DOC: &CStr = c"getQNames()

Return the qualified names of all attributes.

>>> import exi.sax
>>> a = exi.sax.AttributesNSImpl({('urn:x', 'a'): '1'}, {('urn:x', 'a'): 'x:a'})
>>> list(a.getQNames())
['x:a']
";

static COPY_DOC: &CStr = c"copy()

Return a copy of this AttributesNSImpl.

>>> import exi.sax
>>> a = exi.sax.AttributesNSImpl({(None, 'k'): 'v'}, {(None, 'k'): 'k'})
>>> a.copy().getValueByQName('k')
'v'
";

/// An `AttributesNSImpl` of two dicts with the same names.
pub(super) fn object(attrs: HostRef, qnames: Option<HostRef>) -> ExiPyVal {
    ExiPyVal::object(AttributesState { attrs, qnames }, &TYPE_DEF)
}

const QNAMES: &CStr = c"failed to copy qnames";

fn new([attrs, qnames]: &[ExiPyVal; 2]) -> PyResult {
    let Some(attrs) = HostRef::from_val(attrs) else {
        return Err(PyError::type_error(c"expected dict for attrs"));
    };
    let Some(qnames) = HostRef::from_val(qnames) else {
        return Err(PyError::type_error(c"expected dict for qnames"));
    };
    Ok(object(copy(&attrs, ATTRS)?, Some(copy(&qnames, QNAMES)?)))
}

fn copied(st: &AttributesState, _: &[ExiPyVal; 0]) -> PyResult {
    let qnames = st.qnames.as_ref().map(|q| copy(q, QNAMES)).transpose()?;
    Ok(object(copy(&st.attrs, ATTRS)?, qnames))
}

/// The `(uri, local)` tuple of a qualified name.
fn name_by_qname(
    st: &AttributesState,
    [qname]: &[ExiPyVal; 1],
) -> PyResult<HostRef> {
    let qname = qname.text(c"expected str qname")?;
    let mut name = None;
    if let Some(qnames) = &st.qnames {
        let _ = dict_foreach(qnames, |key, val| {
            if val.as_utf8() == Some(qname) {
                name = HostRef::from_val(key);
                return false;
            }
            true
        });
    }
    name.ok_or(PyError::new(ExiPyErr::KeyError, c"qname not found"))
}

fn value_by_qname(st: &AttributesState, args: &[ExiPyVal; 1]) -> PyResult {
    get_item(st, &name_by_qname(st, args)?.as_val())
}

fn qname_by_name(st: &AttributesState, [name]: &[ExiPyVal; 1]) -> PyResult {
    let Some(qnames) = &st.qnames else {
        return Err(PyError::new(ExiPyErr::KeyError, c"name not found"));
    };
    call_method(qnames, c"__getitem__", &[*name])
}

fn qnames(st: &AttributesState, _: &[ExiPyVal; 0]) -> PyResult {
    let Some(qnames) = &st.qnames else {
        return Err(PyError::runtime(c"qnames missing"));
    };
    call_method(qnames, c"values", &[])
}

static METHODS: &[ExiPyMethodDef] = methods! {
    "getValueByQName"(1) => value_by_qname, GET_VALUE_QNAME_DOC;
    "getNameByQName"(1) => name_by_qname, GET_NAME_QNAME_DOC;
    "getQNameByName"(1) => qname_by_name, GET_QNAME_NAME_DOC;
    "getQNames"(0) => qnames, GET_QNAMES_DOC;
    "copy"(0) => copied, COPY_DOC;
};

/// Type descriptor for `exi.sax.AttributesNSImpl`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!("AttributesNSImpl"(
        2,
        c"AttributesNSImpl(attrs, qnames) requires 2 arguments"
    ) => new),
    free_fn: Some(free::<AttributesState>),
    len_fn: length!(length),
    contains_fn: lookup!(contains),
    getitem_fn: lookup!(get_item),
    base_type: &AttributesImpl::TYPE_DEF,
    methods: METHODS.as_ptr(),
    ..ExiPyTypeDef::new(c"AttributesNSImpl", c"exi.sax.AttributesNSImpl", DOC)
};
