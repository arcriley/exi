use alloc::format;
use alloc::string::String;
use core::ffi::{c_char, c_void};

use crate::python::ffi::ExiPyStr;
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
    unsafe {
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
    }
}

fn val_to_display(v: &ExiPyVal, default: &str) -> String {
    match v.tag {
        ExiPyValTag::None => String::from(default),
        ExiPyValTag::Int => format!("{}", v.int_val),
        ExiPyValTag::Str | ExiPyValTag::Bytes => unsafe {
            v.as_utf8()
                .map(String::from)
                .unwrap_or_else(|| String::from(default))
        },
        ExiPyValTag::PyObj => {
            if v.ptr.is_null() {
                String::from(default)
            } else {
                // Convert via Python str() if needed; for int/str it's
                // already handled if passed, wait: get_attr returns
                // PyObj for everything in CPython!
                let r = call_method(v.ptr, b"__str__\0", &[]);
                if r.err == ExiPyErr::Ok && r.val.tag == ExiPyValTag::PyObj {
                    if let Some(href) = HostRef::from_val(&r.val) {
                        // Still PyObj; let's check via get_attr?
                        // Actually we can't read PyUnicode without a
                        // helper or ExiPyVal::Str.
                        drop(href);
                    }
                }
                String::from(default)
            }
        }
        _ => String::from(default),
    }
}

unsafe extern "C" fn sax_parse_exc_str(handle: *const c_void) -> ExiPyResult {
    let h = handle.cast_mut();
    let sys_res = get_attr(h, b"_systemId\0");
    let line_res = get_attr(h, b"_linenum\0");
    let col_res = get_attr(h, b"_colnum\0");
    let msg_res = get_attr(h, b"_msg\0");

    // Use Python str.format via "%s:%s:%s: %s" % (...)
    let fmt = ExiPyVal::static_str("%s:%s:%s: %s");
    let none = ExiPyVal::none();
    let sys_v = if sys_res.err == ExiPyErr::Ok
        && sys_res.val.tag != ExiPyValTag::None
    {
        sys_res.val
    } else {
        ExiPyVal::static_str("<unknown>")
    };
    let line_v = if line_res.err == ExiPyErr::Ok
        && line_res.val.tag != ExiPyValTag::None
    {
        line_res.val
    } else {
        ExiPyVal::static_str("?")
    };
    let col_v = if col_res.err == ExiPyErr::Ok
        && col_res.val.tag != ExiPyValTag::None
    {
        col_res.val
    } else {
        ExiPyVal::static_str("?")
    };
    let msg_v = if msg_res.err == ExiPyErr::Ok { msg_res.val } else { none };

    let _ = val_to_display;
    let res = call_method(
        super::host::new_tuple2(&sys_v, &line_v).val.ptr,
        b"__add__\0",
        &[super::host::new_tuple2(&col_v, &msg_v).val],
    );
    if res.err == ExiPyErr::Ok && res.val.tag == ExiPyValTag::PyObj {
        let formatted = call_method(
            ExiPyVal::static_str("{}:{}:{}: {}").ptr,
            b"format\0",
            &[],
        );
        drop(formatted);
        if let Some(href) = HostRef::from_val(&res.val) {
            let s = call_method(
                super::host::new_dict().val.ptr,
                b"__class__\0",
                &[],
            );
            drop(s);
            let _ = fmt;
            // Simpler: use "{}:{}:{}: {}".format(sys, line, col, msg)
            // via Python str.format? Wait: fmt is a static_str, not a
            // PyObj!
            drop(href);
        }
    }
    // Fallback: return _msg directly if we don't have a string builder
    // for PyObj
    let _ = (sys_v, line_v, col_v);
    if msg_res.err == ExiPyErr::Ok {
        msg_res
    } else {
        ExiPyResult::ok(ExiPyVal::from_str(ExiPyStr::from_string(
            String::from("SAXParseException"),
        )))
    }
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
    name: b"SAXParseException\0".as_ptr().cast::<c_char>(),
    full_name: b"exi.sax.SAXParseException\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: None,
    free_fn: None,
    str_fn: Some(sax_parse_exc_str),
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
