use core::ffi::CStr;

use crate::python::call::free;
use crate::python::ffi::{ExiPyMethodDef, ExiPyTypeDef};
use crate::python::value::{ExiPyVal, ExiPyValTag, PyError, PyResult};

use super::host::{HostRef, call_method, dict_foreach, notify, tuple2_parts};

static DOC: &CStr = c"AttributesImpl(attrs)

Interface for a list of XML attributes.

>>> import exi.sax
>>> a = exi.sax.AttributesImpl({'id': '1', 'class': 'btn'})
>>> len(a)
2
>>> a['id']
'1'
>>> 'class' in a
True
>>> a.get('missing', 'default')
'default'
";

static GET_LEN_DOC: &CStr = c"getLength()

Return the number of attributes.

>>> import exi.sax
>>> exi.sax.AttributesImpl({'a': '1'}).getLength()
1
";

static GET_TYPE_DOC: &CStr = c"getType(name)

Return the type of the attribute 'name' (always 'CDATA').

>>> import exi.sax
>>> exi.sax.AttributesImpl({'a': '1'}).getType('a')
'CDATA'
";

static GET_VALUE_DOC: &CStr = c"getValue(name)

Return the value of the attribute 'name'.

>>> import exi.sax
>>> exi.sax.AttributesImpl({'a': '1'}).getValue('a')
'1'
";

static GET_VALUE_QNAME_DOC: &CStr = c"getValueByQName(name)

Return the value of the attribute with qualified name 'name'.

>>> import exi.sax
>>> exi.sax.AttributesImpl({'a': '1'}).getValueByQName('a')
'1'
";

static GET_NAME_QNAME_DOC: &CStr = c"getNameByQName(name)

Return the namespace name for qualified name 'name'.

>>> import exi.sax
>>> exi.sax.AttributesImpl({'a': '1'}).getNameByQName('a')
'a'
";

static GET_QNAME_NAME_DOC: &CStr = c"getQNameByName(name)

Return the qualified name for attribute 'name'.

>>> import exi.sax
>>> exi.sax.AttributesImpl({'a': '1'}).getQNameByName('a')
'a'
";

static GET_NAMES_DOC: &CStr = c"getNames()

Return the names of the attributes.

>>> import exi.sax
>>> list(exi.sax.AttributesImpl({'a': '1'}).getNames())
['a']
";

static GET_QNAMES_DOC: &CStr = c"getQNames()

Return the qualified names of the attributes.

>>> import exi.sax
>>> list(exi.sax.AttributesImpl({'a': '1'}).getQNames())
['a']
";

static KEYS_DOC: &CStr = c"keys()

Return a view of the attribute names.

>>> import exi.sax
>>> list(exi.sax.AttributesImpl({'a': '1'}).keys())
['a']
";

static ITEMS_DOC: &CStr = c"items()

Return a view of (name, value) pairs.

>>> import exi.sax
>>> list(exi.sax.AttributesImpl({'a': '1'}).items())
[('a', '1')]
";

static VALUES_DOC: &CStr = c"values()

Return a view of attribute values.

>>> import exi.sax
>>> list(exi.sax.AttributesImpl({'a': '1'}).values())
['1']
";

static GET_DOC: &CStr = c"get(name, alternative=None)

Return the value for 'name' if present, else 'alternative'.

>>> import exi.sax
>>> exi.sax.AttributesImpl({'a': '1'}).get('b', 'x')
'x'
";

static COPY_DOC: &CStr = c"copy()

Return a copy of this AttributesImpl.

>>> import exi.sax
>>> a = exi.sax.AttributesImpl({'a': '1'})
>>> a.copy()['a']
'1'
";

/// The state of `AttributesImpl` and `AttributesNSImpl`.
pub struct AttributesState {
    /// Names to values. A name is a `str`, or a `(uri, local)` tuple in
    /// `AttributesNSImpl`.
    pub attrs: HostRef,
    /// `(uri, local)` tuples to qualified names.
    pub qnames: Option<HostRef>,
}

impl AttributesState {
    /// An `AttributesImpl` of `attrs`.
    pub fn new(attrs: HostRef) -> Self {
        Self { attrs, qnames: None }
    }

    pub fn into_object(self) -> ExiPyVal {
        ExiPyVal::object(self, &TYPE_DEF)
    }
}

/// A shallow copy of a `dict`.
pub(super) fn copy(dict: &HostRef, msg: &'static CStr) -> PyResult<HostRef> {
    HostRef::from_val(&call_method(dict, c"copy", &[])?)
        .ok_or(PyError::runtime(msg))
}

pub(super) const ATTRS: &CStr = c"failed to copy attrs";

fn new([attrs]: &[ExiPyVal; 1]) -> PyResult {
    let Some(attrs) = HostRef::from_val(attrs) else {
        let msg = c"AttributesImpl() expected a dict";
        return Err(PyError::type_error(msg));
    };
    Ok(AttributesState::new(copy(&attrs, ATTRS)?).into_object())
}

pub(super) fn length(st: &AttributesState) -> isize {
    let mut count = 0;
    let counted = dict_foreach(&st.attrs, |_, _| {
        count += 1;
        true
    });
    if counted.is_ok() { count } else { -1 }
}

/// Two names are equal: strings, or tuples of a string or `None` and a
/// string.
fn same_name(a: &ExiPyVal, b: &ExiPyVal) -> bool {
    let same = |a: &ExiPyVal, b: &ExiPyVal| {
        a.as_utf8().is_some_and(|text| Some(text) == b.as_utf8())
    };
    if a.as_utf8().is_some() && b.as_utf8().is_some() {
        return same(a, b);
    }
    let (Some((a_uri, a)), Some((b_uri, b))) =
        (tuple2_parts(a), tuple2_parts(b))
    else {
        return false;
    };
    let none = |v: &ExiPyVal| v.tag == ExiPyValTag::None;
    let same_uri = none(&a_uri) && none(&b_uri) || same(&a_uri, &b_uri);
    same_uri && same(&a, &b)
}

pub(super) fn contains(
    st: &AttributesState,
    key: &ExiPyVal,
) -> PyResult<bool> {
    let mut found = false;
    dict_foreach(&st.attrs, |name, _| {
        found = same_name(key, name);
        !found
    })?;
    Ok(found)
}

pub(super) fn get_item(st: &AttributesState, key: &ExiPyVal) -> PyResult {
    call_method(&st.attrs, c"__getitem__", &[*key])
}

/// Without namespaces a name is its own qualified name.
fn own_name(st: &AttributesState, [name]: &[ExiPyVal; 1]) -> PyResult {
    notify(&st.attrs, c"__getitem__", &[*name])?;
    Ok(*name)
}

fn names(st: &AttributesState, _: &[ExiPyVal; 0]) -> PyResult {
    call_method(&st.attrs, c"keys", &[])
}

fn get(st: &AttributesState, [name, alternative]: &[ExiPyVal; 2]) -> PyResult {
    if name.set().is_none() {
        let msg = c"get() missing required argument: 'name'";
        return Err(PyError::type_error(msg));
    }
    let alternative = *alternative.given().unwrap_or(&ExiPyVal::NONE);
    call_method(&st.attrs, c"get", &[*name, alternative])
}

fn copied(st: &AttributesState, _: &[ExiPyVal; 0]) -> PyResult {
    Ok(AttributesState::new(copy(&st.attrs, ATTRS)?).into_object())
}

type State = AttributesState;

static METHODS: &[ExiPyMethodDef] = methods! {
    "getLength"(0) => |st, _| length(st), GET_LEN_DOC;
    "getType"(1) => |(), _| ExiPyVal::static_str("CDATA"), GET_TYPE_DOC;
    "getValue"(1) => |st, [name]| get_item(st, name), GET_VALUE_DOC;
    "getValueByQName"(1) => |st, [name]| get_item(st, name),
        GET_VALUE_QNAME_DOC;
    "getNameByQName"(1) => own_name, GET_NAME_QNAME_DOC;
    "getQNameByName"(1) => own_name, GET_QNAME_NAME_DOC;
    "getNames"(0) => names, GET_NAMES_DOC;
    "getQNames"(0) => names, GET_QNAMES_DOC;
    "keys"(0) => names, KEYS_DOC;
    "items"(0) => |st: &State, _| call_method(&st.attrs, c"items", &[]),
        ITEMS_DOC;
    "values"(0) => |st: &State, _| call_method(&st.attrs, c"values", &[]),
        VALUES_DOC;
    "get"["name", "alternative"] => get, GET_DOC;
    "copy"(0) => copied, COPY_DOC;
};

/// Type descriptor for `exi.sax.AttributesImpl`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!(
        "AttributesImpl"(1, c"AttributesImpl(attrs) requires 1 argument")
            => new
    ),
    free_fn: Some(free::<AttributesState>),
    len_fn: length!(length),
    contains_fn: lookup!(contains),
    getitem_fn: lookup!(get_item),
    methods: METHODS.as_ptr(),
    ..ExiPyTypeDef::new(c"AttributesImpl", c"exi.sax.AttributesImpl", DOC)
};
