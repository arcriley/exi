use core::ffi::{c_char, c_void};

use crate::python::ffi::{
    ExiPyErr, ExiPyKwName, ExiPyMethodDef, ExiPyPropDef, ExiPyResult,
    ExiPyTypeDef, ExiPyVal, ExiPyValTag,
};

use super::SAXException;
use super::host::{HostRef, call_method, get_attr, set_attr};

static DOC: &[u8] = b"\
SAXParseException(msg, exception, locator)\n\
\n\
Encapsulate an XML parse error or warning with location information.\n\
\n\
    >>> import exi.sax\n\
    >>> loc = exi.sax.Locator()\n\
    >>> e = exi.sax.SAXParseException('syntax error', None, loc)\n\
    >>> e.getMessage()\n\
    'syntax error'\n\
    >>> e.getLineNumber()\n\
    -1\n\0";

static GET_COL_DOC: &[u8] = b"\
getColumnNumber()\n\n\
Return the column number where the exception occurred.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.SAXParseException('err', None, exi.sax.Locator()).getColumnNumber()\n\
    -1\n\0";

static GET_LINE_DOC: &[u8] = b"\
getLineNumber()\n\n\
Return the line number where the exception occurred.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.SAXParseException('err', None, exi.sax.Locator()).getLineNumber()\n\
    -1\n\0";

static GET_PUBLIC_DOC: &[u8] = b"\
getPublicId()\n\n\
Return the public identifier of the entity where the exception occurred.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.SAXParseException('err', None, exi.sax.Locator()).getPublicId() is None\n\
    True\n\0";

static GET_SYSTEM_DOC: &[u8] = b"\
getSystemId()\n\n\
Return the system identifier of the entity where the exception occurred.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.SAXParseException('err', None, exi.sax.Locator()).getSystemId() is None\n\
    True\n\0";

static KW_NAMES: &[ExiPyKwName] = &[
    ExiPyKwName::from_bytes(b"msg\0"),
    ExiPyKwName::from_bytes(b"exception\0"),
    ExiPyKwName::from_bytes(b"locator\0"),
    ExiPyKwName::NULL,
];

unsafe extern "C" fn sax_parse_exc_init(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc < 3 || argv.is_null() {
            return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"SAXParseException(msg, exception, locator) requires 3 arguments\0",
        );
        }
        let args = core::slice::from_raw_parts(argv, argc);
        for a in &args[..3] {
            if a.tag == ExiPyValTag::Unset {
                return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"SAXParseException(msg, exception, locator) requires 3 arguments\0",
            );
            }
        }
        let res = SAXException::sax_exception_init(handle, 2, argv);
        if res.err != ExiPyErr::Ok {
            return res;
        }
        let loc = &args[2];
        let res = set_attr(handle, b"_locator\0", loc);
        if res.err != ExiPyErr::Ok {
            return res;
        }
        if let Some(loc_ref) = HostRef::from_val(loc) {
            for (meth, attr) in [
                (b"getSystemId\0".as_slice(), b"_systemId\0".as_slice()),
                (b"getColumnNumber\0".as_slice(), b"_colnum\0".as_slice()),
                (b"getLineNumber\0".as_slice(), b"_linenum\0".as_slice()),
            ] {
                let r = call_method(loc_ref.as_ptr(), meth, &[]);
                if r.err == ExiPyErr::Ok {
                    let _ = set_attr(handle, attr, &r.val);
                    let _ = super::host::discard_result(r);
                } else {
                    let _ = set_attr(handle, attr, &ExiPyVal::none());
                }
            }
        } else {
            let _ = set_attr(handle, b"_systemId\0", &ExiPyVal::none());
            let _ = set_attr(handle, b"_colnum\0", &ExiPyVal::none());
            let _ = set_attr(handle, b"_linenum\0", &ExiPyVal::none());
        }
        ExiPyResult::ok_none()
    })
}

unsafe extern "C" fn sax_parse_exc_get_col(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    if argc != 0 {
        return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"getColumnNumber() takes 0 arguments\0",
        );
    }
    get_attr(handle, b"_colnum\0")
}

unsafe extern "C" fn sax_parse_exc_get_line(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    if argc != 0 {
        return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"getLineNumber() takes 0 arguments\0",
        );
    }
    get_attr(handle, b"_linenum\0")
}

unsafe extern "C" fn sax_parse_exc_get_public(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    if argc != 0 {
        return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"getPublicId() takes 0 arguments\0",
        );
    }
    let loc = get_attr(handle, b"_locator\0");
    if loc.err != ExiPyErr::Ok || loc.val.tag != ExiPyValTag::PyObj {
        return ExiPyResult::ok_none();
    }
    let Some(href) = HostRef::from_val(&loc.val) else {
        return ExiPyResult::ok_none();
    };
    call_method(href.as_ptr(), b"getPublicId\0", &[])
}

unsafe extern "C" fn sax_parse_exc_get_system(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    if argc != 0 {
        return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"getSystemId() takes 0 arguments\0",
        );
    }
    get_attr(handle, b"_systemId\0")
}

static METHODS: &[ExiPyMethodDef] = &[
    ExiPyMethodDef::new(
        b"getColumnNumber\0",
        GET_COL_DOC,
        sax_parse_exc_get_col,
    ),
    ExiPyMethodDef::new(
        b"getLineNumber\0",
        GET_LINE_DOC,
        sax_parse_exc_get_line,
    ),
    ExiPyMethodDef::new(
        b"getPublicId\0",
        GET_PUBLIC_DOC,
        sax_parse_exc_get_public,
    ),
    ExiPyMethodDef::new(
        b"getSystemId\0",
        GET_SYSTEM_DOC,
        sax_parse_exc_get_system,
    ),
    ExiPyMethodDef::SENTINEL,
];

static PROPS: &[ExiPyPropDef] = &[ExiPyPropDef::SENTINEL];

/// Type descriptor for `exi.sax.SAXParseException`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    name: c"SAXParseException".as_ptr(),
    full_name: c"exi.sax.SAXParseException".as_ptr(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: None,
    free_fn: None,
    str_fn: SAXException::TYPE_DEF.str_fn,
    len_fn: None,
    contains_fn: None,
    getitem_fn: None,
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: &SAXException::TYPE_DEF,
    is_exception: true,
    basetype: true,
    init_fn: Some(sax_parse_exc_init),
    new_kw_names: KW_NAMES.as_ptr(),
};
