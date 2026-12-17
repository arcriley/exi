use alloc::boxed::Box;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::python::ffi::{
    ExiPyErr, ExiPyMethodDef, ExiPyPropDef, ExiPyResult, ExiPyTypeDef,
    ExiPyVal,
};

static DOC: &[u8] = b"\
EntityResolver()\n\
\n\
Basic interface for resolving external entities.\n\
\n\
    >>> import exi.sax\n\
    >>> r = exi.sax.EntityResolver()\n\
    >>> r.resolveEntity(None, 'http://example.com/a.dtd')\n\
    'http://example.com/a.dtd'\n\0";

static RESOLVE_DOC: &[u8] = b"\
resolveEntity(publicId, systemId)\n\n\
Resolve the system identifier of an entity.\n\
\n\
    >>> import exi.sax\n\
    >>> exi.sax.EntityResolver().resolveEntity('-//test', 'test.dtd')\n\
    'test.dtd'\n\0";

struct EntityResolverState;

unsafe extern "C" fn er_new(
    argc: usize,
    _argv: *const ExiPyVal,
) -> ExiPyResult {
    if argc != 0 {
        return ExiPyResult::err(
            ExiPyErr::TypeError,
            b"EntityResolver() takes 0 arguments\0",
        );
    }
    let ptr = Box::into_raw(Box::new(EntityResolverState));
    ExiPyResult::ok(ExiPyVal::obj(ptr.cast::<c_void>(), &TYPE_DEF))
}

unsafe extern "C" fn er_free(handle: *mut c_void) {
    crate::python::ffi::guard(|| unsafe {
        if !handle.is_null() {
            drop(Box::from_raw(handle.cast::<EntityResolverState>()));
        }
    })
}

unsafe extern "C" fn er_resolve(
    _handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    crate::python::ffi::guard(|| unsafe {
        if argc != 2 || argv.is_null() {
            return ExiPyResult::err(
                ExiPyErr::TypeError,
                b"resolveEntity() takes 2 arguments\0",
            );
        }
        let args = core::slice::from_raw_parts(argv, 2);
        ExiPyResult::ok(args[1])
    })
}

static METHODS: &[ExiPyMethodDef] = &[
    ExiPyMethodDef::new(b"resolveEntity\0", RESOLVE_DOC, er_resolve),
    ExiPyMethodDef::SENTINEL,
];

static PROPS: &[ExiPyPropDef] = &[ExiPyPropDef::SENTINEL];

/// Type descriptor for `exi.sax.EntityResolver`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    name: c"EntityResolver".as_ptr(),
    full_name: c"exi.sax.EntityResolver".as_ptr(),
    doc: DOC.as_ptr().cast::<c_char>(),
    accepts_stream: false,
    new_fn: Some(er_new),
    free_fn: Some(er_free),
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
