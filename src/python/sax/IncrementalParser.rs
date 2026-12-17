use alloc::boxed::Box;
use core::ffi::{c_char, c_void};

use crate::python::ffi::{
    ExiPyErr, ExiPyKwName, ExiPyMethodDef, ExiPyPropDef, ExiPyResult,
    ExiPyTypeDef, ExiPyVal, ExiPyValTag,
};

use super::XMLReader::{self, XMLReaderState, xmlreader_free};

static DOC: &[u8] = b"\
IncrementalParser(bufsize=65536)\n\
\n\
Incremental XML parser that processes chunks fed via feed() and close().\n\
\n\
    >>> import exi.sax\n\
    >>> class H(exi.sax.ContentHandler):\n\
    ...     def __init__(self):\n\
    ...         self.text = []\n\
    ...     def characters(self, s):\n\
    ...         self.text.append(s)\n\
    >>> p = exi.sax.IncrementalParser()\n\
    >>> h = H()\n\
    >>> p.setContentHandler(h)\n\
    >>> p.feed(b'<msg>hel')\n\
    >>> p.feed(b'lo</msg>')\n\
    >>> p.close()\n\
    >>> ''.join(h.text)\n\
    'hello'\n\0";

static FEED_DOC: &[u8] = b"\
feed(data)\n\n\
Feed a chunk of XML data (str or bytes) to the parser.\n\
\n\
    >>> import exi.sax\n\
    >>> p = exi.sax.IncrementalParser()\n\
    >>> p.feed('<a/>')\n\
    >>> p.close()\n\0";

static CLOSE_DOC: &[u8] = b"\
close()\n\n\
Signal end-of-input, flush remaining events, and reset the parser.\n\
\n\
    >>> import exi.sax\n\
    >>> p = exi.sax.IncrementalParser()\n\
    >>> p.feed('<root/>')\n\
    >>> p.close()\n\0";

static RESET_DOC: &[u8] = b"\
reset()\n\n\
Reset the parser so it can parse a new document.\n\
\n\
    >>> import exi.sax\n\
    >>> p = exi.sax.IncrementalParser()\n\
    >>> p.feed('<a/>')\n\
    >>> p.reset()\n\
    >>> p.feed('<b/>')\n\
    >>> p.close()\n\0";

static NEW_KW_NAMES: &[ExiPyKwName] =
    &[ExiPyKwName::from_bytes(b"bufsize\0"), ExiPyKwName::NULL];

unsafe extern "C" fn inc_new(
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc > 1 {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"IncrementalParser() takes at most 1 argument\0",
            );
        }
        if argc == 1 && !argv.is_null() {
            let arg = &*argv;
            if arg.tag != ExiPyValTag::Unset && arg.tag != ExiPyValTag::Int {
                return ExiPyResult::err(
                    ExiPyErr::TypeError,
                    b"bufsize must be an int\0",
                );
            }
        }
        let ptr = Box::into_raw(Box::new(XMLReaderState::new()));
        ExiPyResult::ok(ExiPyVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
    })
}

unsafe extern "C" fn inc_feed(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 1 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"feed() takes 1 argument\0",
            );
        }
        let Some(bytes) = (&*argv).as_bytes() else {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"feed() expects str or bytes\0",
            );
        };
        let st = &mut *handle.cast::<XMLReaderState>();
        st.feed_bytes(bytes, false)
    })
}

unsafe extern "C" fn inc_close(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 0 {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"close() takes 0 arguments\0",
            );
        }
        let st = &mut *handle.cast::<XMLReaderState>();
        let r = st.feed_bytes(&[], true);
        st.reset_engine();
        r
    })
}

unsafe extern "C" fn inc_reset(
    handle: *mut c_void,
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 0 {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"reset() takes 0 arguments\0",
            );
        }
        let st = &mut *handle.cast::<XMLReaderState>();
        st.reset_engine();
        ExiPyResult::ok_none()
    })
}

static METHODS: &[ExiPyMethodDef] = &[
    ExiPyMethodDef::new(b"feed\0", FEED_DOC, inc_feed),
    ExiPyMethodDef::new(b"close\0", CLOSE_DOC, inc_close),
    ExiPyMethodDef::new(b"reset\0", RESET_DOC, inc_reset),
    ExiPyMethodDef::SENTINEL,
];

static PROPS: &[ExiPyPropDef] = &[ExiPyPropDef::SENTINEL];

/// Type descriptor for `exi.sax.IncrementalParser`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    name: c"IncrementalParser".as_ptr(),
    full_name: c"exi.sax.IncrementalParser".as_ptr(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(inc_new),
    free_fn: Some(xmlreader_free),
    str_fn: None,
    len_fn: None,
    contains_fn: None,
    getitem_fn: None,
    setitem_fn: None,
    methods: METHODS.as_ptr(),
    props: PROPS.as_ptr(),
    base_type: &XMLReader::TYPE_DEF,
    is_exception: false,
    basetype: true,
    init_fn: None,
    new_kw_names: NEW_KW_NAMES.as_ptr(),
};
