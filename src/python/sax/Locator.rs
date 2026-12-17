use alloc::boxed::Box;
use alloc::string::String;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::python::ffi::{
    ExiPyErr, ExiPyMethodDef, ExiPyPropDef, ExiPyResult, ExiPyTypeDef,
    ExiPyVal,
};

use super::host::str_to_val;

static DOC: &[u8] = b"\
Locator()\n\
\n\
Interface for associating a SAX event with a document location.\n\
\n\
    >>> import exi.sax\n\
    >>> loc = exi.sax.Locator()\n\
    >>> loc.getLineNumber()\n\
    -1\n\
    >>> loc.getColumnNumber()\n\
    -1\n\0";

static GET_COL_DOC: &[u8] = b"\
getColumnNumber()\n\n\
Return the column number where the current event ends.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.Locator().getColumnNumber()\n\
    -1\n\0";

static GET_LINE_DOC: &[u8] = b"\
getLineNumber()\n\n\
Return the line number where the current event ends.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.Locator().getLineNumber()\n\
    -1\n\0";

static GET_PUBLIC_DOC: &[u8] = b"\
getPublicId()\n\n\
Return the public identifier for the current event.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.Locator().getPublicId() is None\n\
    True\n\0";

static GET_SYSTEM_DOC: &[u8] = b"\
getSystemId()\n\n\
Return the system identifier for the current event.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.Locator().getSystemId() is None\n\
    True\n\0";

pub struct LocatorState {
    pub line: isize,
    pub column: isize,
    pub public_id: Option<String>,
    pub system_id: Option<String>,
}

impl LocatorState {
    pub fn new_default() -> Self {
        Self { line: -1, column: -1, public_id: None, system_id: None }
    }
}

/// Allocates a new `Locator` object with the given position and ids.
pub(crate) fn make_locator(
    line: isize,
    column: isize,
    public_id: Option<String>,
    system_id: Option<String>,
) -> ExiPyVal {
    let ptr = Box::into_raw(Box::new(LocatorState {
        line,
        column,
        public_id,
        system_id,
    }));
    ExiPyVal::obj(ptr.cast::<c_void>(), &TYPE_DEF)
}

unsafe extern "C" fn loc_new(
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    if argc != 0 {
        return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"Locator() takes 0 arguments\0",
        );
    }
    let ptr = Box::into_raw(Box::new(LocatorState::new_default()));
    ExiPyResult::ok(ExiPyVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

unsafe extern "C" fn loc_free(handle: *mut c_void) {
    crate::python::ffi::guard(|| unsafe {
        if !handle.is_null() {
            drop(Box::from_raw(handle.cast::<LocatorState>()));
        }
    })
}

unsafe extern "C" fn loc_get_col(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 0 {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"getColumnNumber() takes 0 arguments\0",
            );
        }
        let st = &*handle.cast::<LocatorState>();
        ExiPyResult::ok(ExiPyVal::int(st.column))
    })
}

unsafe extern "C" fn loc_get_line(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 0 {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"getLineNumber() takes 0 arguments\0",
            );
        }
        let st = &*handle.cast::<LocatorState>();
        ExiPyResult::ok(ExiPyVal::int(st.line))
    })
}

unsafe extern "C" fn loc_get_public(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 0 {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"getPublicId() takes 0 arguments\0",
            );
        }
        let st = &*handle.cast::<LocatorState>();
        match &st.public_id {
            Some(s) => ExiPyResult::ok(str_to_val(s)),
            None => ExiPyResult::ok_none(),
        }
    })
}

unsafe extern "C" fn loc_get_system(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 0 {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"getSystemId() takes 0 arguments\0",
            );
        }
        let st = &*handle.cast::<LocatorState>();
        match &st.system_id {
            Some(s) => ExiPyResult::ok(str_to_val(s)),
            None => ExiPyResult::ok_none(),
        }
    })
}

static METHODS: &[ExiPyMethodDef] = &[
    ExiPyMethodDef::new(b"getColumnNumber\0", GET_COL_DOC, loc_get_col),
    ExiPyMethodDef::new(b"getLineNumber\0", GET_LINE_DOC, loc_get_line),
    ExiPyMethodDef::new(b"getPublicId\0", GET_PUBLIC_DOC, loc_get_public),
    ExiPyMethodDef::new(b"getSystemId\0", GET_SYSTEM_DOC, loc_get_system),
    ExiPyMethodDef::SENTINEL,
];

static PROPS: &[ExiPyPropDef] = &[ExiPyPropDef::SENTINEL];

/// Type descriptor for `exi.sax.Locator`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    name: c"Locator".as_ptr(),
    full_name: c"exi.sax.Locator".as_ptr(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(loc_new),
    free_fn: Some(loc_free),
    str_fn: None,
    len_fn: None,
    contains_fn: None,
    getitem_fn: None,
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: ptr::null(),
    is_exception: false,
    basetype: true,
    init_fn: None,
    new_kw_names: ptr::null(),
};
