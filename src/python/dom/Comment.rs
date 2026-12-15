use core::ffi::c_char;
use core::ptr;

use crate::python::ffi::{
    ExiPyErr, ExiPyMethodDef, ExiPyPropDef, ExiPyResult, ExiPyTypeDef,
    ExiPyVal,
};

use super::Node::{self, node_free, node_str};
use super::Text::{chardata_get, chardata_len, chardata_set};

static DOC: &[u8] = b"\
Comment()\n\
\n\
Represents an XML comment node.\n\
\n\
    >>> import exi.dom\n\
    >>> doc = exi.dom.Document()\n\
    >>> c = doc.createComment(' note ')\n\
    >>> c.data\n\
    ' note '\n\
    >>> c.toxml()\n\
    '<!-- note -->'\n\0";

unsafe extern "C" fn comment_new(
    _argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    ExiPyResult::err(
        ExiPyErr::TypeError,
        b"use Document.createComment() to create Comment nodes\0",
    )
}

static METHODS: &[ExiPyMethodDef] = &[ExiPyMethodDef::SENTINEL];
static PROPS: &[ExiPyPropDef] = &[
    ExiPyPropDef {
        name: b"data\0".as_ptr().cast::<c_char>(),
        doc: b"Text content of the comment.\0".as_ptr().cast::<c_char>(),
        get: Some(chardata_get),
        set: Some(chardata_set),
    },
    ExiPyPropDef {
        name: b"length\0".as_ptr().cast::<c_char>(),
        doc: b"Number of characters in the comment.\0"
            .as_ptr()
            .cast::<c_char>(),
        get: Some(chardata_len),
        set: None,
    },
    ExiPyPropDef::SENTINEL,
];

/// Type descriptor for `exi.dom.Comment`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    name: b"Comment\0".as_ptr().cast::<c_char>(),
    full_name: b"exi.dom.Comment\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(comment_new),
    free_fn: Some(node_free),
    str_fn: Some(node_str),
    len_fn: None,
    contains_fn: None,
    getitem_fn: None,
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: &Node::TYPE_DEF,
    is_exception: false,
    basetype: true,
    init_fn: None,
    new_kw_names: ptr::null(),
};
