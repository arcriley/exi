//! Table-driven C ABI descriptors for modules, types, methods, and
//! properties.
//!
//! Each Python module (`exi`, `exi.sax`, `exi.dom`)
//! and each exposed type (`Document`, `Element`, `Comment`,
//! `ProcessingInstruction`) exports static `#[repr(C)]` metadata tables
//! used by the CPython adapter.

use core::ffi::{CStr, c_char, c_void};
use core::ptr;

use super::call::guard;
use super::value::{ExiPyResult, ExiPyVal};

pub type ExiPyNewFn =
    unsafe extern "C" fn(argc: usize, argv: *const ExiPyVal) -> ExiPyResult;
pub type ExiPyFreeFn = unsafe extern "C" fn(handle: *mut c_void);
pub type ExiPyStrFn =
    unsafe extern "C" fn(handle: *const c_void) -> ExiPyResult;
pub type ExiPyLenFn = unsafe extern "C" fn(handle: *const c_void) -> isize;
pub type ExiPyContainsFn = unsafe extern "C" fn(
    handle: *const c_void,
    key: *const ExiPyVal,
) -> ExiPyResult;
pub type ExiPyGetItemFn = unsafe extern "C" fn(
    handle: *const c_void,
    key: *const ExiPyVal,
) -> ExiPyResult;
pub type ExiPySetItemFn = unsafe extern "C" fn(
    handle: *mut c_void,
    key: *const ExiPyVal,
    val: *const ExiPyVal,
) -> ExiPyResult;
pub type ExiPyMethodFn = unsafe extern "C" fn(
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult;
pub type ExiPyGetPropFn =
    unsafe extern "C" fn(handle: *const c_void) -> ExiPyResult;
pub type ExiPySetPropFn = unsafe extern "C" fn(
    handle: *mut c_void,
    val: *const ExiPyVal,
) -> ExiPyResult;

/// Wrapper around `*const c_char` so null-terminated keyword name
/// arrays can live in `static`.
#[repr(transparent)]
#[derive(Copy, Clone)]
pub struct ExiPyKwName(pub *const c_char);

impl ExiPyKwName {
    pub const NULL: Self = Self(ptr::null());
}

unsafe impl Sync for ExiPyKwName {}

/// Descriptor for a method on a type or module (null-terminated by
/// `name == null`).
#[repr(C)]
pub struct ExiPyMethodDef {
    pub name: *const c_char,
    pub doc: *const c_char,
    pub func: Option<ExiPyMethodFn>,
    pub kw_names: *const ExiPyKwName,
}

impl ExiPyMethodDef {
    pub const SENTINEL: Self = Self {
        name: ptr::null(),
        doc: ptr::null(),
        func: None,
        kw_names: ptr::null(),
    };
}

unsafe impl Sync for ExiPyMethodDef {}

/// Descriptor for a property on a type (null-terminated by `name ==
/// null`).
#[repr(C)]
pub struct ExiPyPropDef {
    pub name: *const c_char,
    pub doc: *const c_char,
    pub get: Option<ExiPyGetPropFn>,
    pub set: Option<ExiPySetPropFn>,
}

impl ExiPyPropDef {
    pub const SENTINEL: Self =
        Self { name: ptr::null(), doc: ptr::null(), get: None, set: None };
}

unsafe impl Sync for ExiPyPropDef {}

/// Descriptor for a module-level constant (null-terminated by `name ==
/// null`).
#[repr(C)]
pub struct ExiPyConstDef {
    pub name: *const c_char,
    pub val: ExiPyVal,
}

impl ExiPyConstDef {
    pub const SENTINEL: Self = Self { name: ptr::null(), val: ExiPyVal::NONE };

    pub const fn new(name: &'static CStr, val: ExiPyVal) -> Self {
        Self { name: name.as_ptr(), val }
    }
}

unsafe impl Sync for ExiPyConstDef {}

/// Descriptor for a Python type exposed by a module.
#[repr(C)]
pub struct ExiPyTypeDef {
    pub name: *const c_char,
    pub full_name: *const c_char,
    pub doc: *const c_char,
    pub accepts_stream: bool,
    pub new_fn: Option<ExiPyNewFn>,
    pub free_fn: Option<ExiPyFreeFn>,
    pub str_fn: Option<ExiPyStrFn>,
    pub len_fn: Option<ExiPyLenFn>,
    pub contains_fn: Option<ExiPyContainsFn>,
    pub getitem_fn: Option<ExiPyGetItemFn>,
    pub setitem_fn: Option<ExiPySetItemFn>,
    pub methods: *const ExiPyMethodDef,
    pub props: *const ExiPyPropDef,
    pub base_type: *const ExiPyTypeDef,
    pub is_exception: bool,
    pub basetype: bool,
    pub init_fn: Option<ExiPyMethodFn>,
    pub new_kw_names: *const ExiPyKwName,
}

unsafe impl Sync for ExiPyTypeDef {}

impl ExiPyTypeDef {
    /// A type that Python can subclass and that has nothing of its own.
    /// A type fills in the rest with `..ExiPyTypeDef::new(...)`.
    pub const fn new(
        name: &'static CStr,
        full_name: &'static CStr,
        doc: &'static CStr,
    ) -> Self {
        Self {
            name: name.as_ptr(),
            full_name: full_name.as_ptr(),
            doc: doc.as_ptr(),
            accepts_stream: false,
            new_fn: None,
            free_fn: None,
            str_fn: None,
            len_fn: None,
            contains_fn: None,
            getitem_fn: None,
            setitem_fn: None,
            methods: ptr::null(),
            props: ptr::null(),
            base_type: ptr::null(),
            is_exception: false,
            basetype: true,
            init_fn: None,
            new_kw_names: ptr::null(),
        }
    }
}

/// Wrapper around `*const ExiPyTypeDef` so null-terminated pointer
/// arrays can live in `static`.
#[repr(transparent)]
pub struct ExiPyTypePtr(pub *const ExiPyTypeDef);

impl ExiPyTypePtr {
    pub const NULL: Self = Self(ptr::null());
}

unsafe impl Sync for ExiPyTypePtr {}

/// Wrapper around `*const ExiPyModuleDef` so null-terminated pointer
/// arrays can live in `static`.
#[repr(transparent)]
pub struct ExiPyModulePtr(pub *const ExiPyModuleDef);

impl ExiPyModulePtr {
    pub const NULL: Self = Self(ptr::null());
}

unsafe impl Sync for ExiPyModulePtr {}

/// Descriptor for a Python module or submodule.
#[repr(C)]
pub struct ExiPyModuleDef {
    pub name: *const c_char,
    pub full_name: *const c_char,
    pub doc: *const c_char,
    pub methods: *const ExiPyMethodDef,
    pub types: *const ExiPyTypePtr,
    pub submodules: *const ExiPyModulePtr,
    pub constants: *const ExiPyConstDef,
}

impl ExiPyModuleDef {
    /// A module without contents. A module fills in the rest with
    /// `..ExiPyModuleDef::new(...)`.
    pub const fn new(
        name: &'static CStr,
        full_name: &'static CStr,
        doc: &'static CStr,
    ) -> Self {
        Self {
            name: name.as_ptr(),
            full_name: full_name.as_ptr(),
            doc: doc.as_ptr(),
            methods: ptr::null(),
            types: ptr::null(),
            submodules: ptr::null(),
            constants: ptr::null(),
        }
    }
}

unsafe impl Sync for ExiPyModuleDef {}

/// Callback for iterating a host dict/mapping. Return `true` to
/// continue, `false` to stop.
pub type ExiPyDictIterFn = unsafe extern "C" fn(
    ctx: *mut c_void,
    key: *const ExiPyVal,
    val: *const ExiPyVal,
) -> bool;

/// Host runtime operations registered by CPython / MicroPython at
/// module init.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct ExiPyHostOps {
    pub incref: Option<unsafe extern "C" fn(obj: *mut c_void) -> *mut c_void>,
    pub decref: Option<unsafe extern "C" fn(obj: *mut c_void)>,
    pub call_method: Option<
        unsafe extern "C" fn(
            obj: *mut c_void,
            name: *const c_char,
            argc: usize,
            argv: *const ExiPyVal,
        ) -> ExiPyResult,
    >,
    pub call_obj: Option<
        unsafe extern "C" fn(
            obj: *mut c_void,
            argc: usize,
            argv: *const ExiPyVal,
        ) -> ExiPyResult,
    >,
    pub has_attr: Option<
        unsafe extern "C" fn(obj: *mut c_void, name: *const c_char) -> bool,
    >,
    pub get_attr: Option<
        unsafe extern "C" fn(
            obj: *mut c_void,
            name: *const c_char,
        ) -> ExiPyResult,
    >,
    pub set_attr: Option<
        unsafe extern "C" fn(
            obj: *mut c_void,
            name: *const c_char,
            val: *const ExiPyVal,
        ) -> ExiPyResult,
    >,
    pub new_dict: Option<unsafe extern "C" fn() -> ExiPyResult>,
    pub dict_set: Option<
        unsafe extern "C" fn(
            dict: *mut c_void,
            key: *const ExiPyVal,
            val: *const ExiPyVal,
        ) -> ExiPyResult,
    >,
    pub dict_foreach: Option<
        unsafe extern "C" fn(
            dict: *mut c_void,
            cb: ExiPyDictIterFn,
            ctx: *mut c_void,
        ) -> ExiPyResult,
    >,
    pub new_tuple2: Option<
        unsafe extern "C" fn(
            a: *const ExiPyVal,
            b: *const ExiPyVal,
        ) -> ExiPyResult,
    >,
    pub tuple2_parts: Option<
        unsafe extern "C" fn(
            obj: *mut c_void,
            a: *mut ExiPyVal,
            b: *mut ExiPyVal,
        ) -> bool,
    >,
    pub is_instance: Option<
        unsafe extern "C" fn(
            obj: *mut c_void,
            type_def: *const ExiPyTypeDef,
        ) -> bool,
    >,
    pub get_stdout: Option<unsafe extern "C" fn() -> ExiPyResult>,
    pub raise_obj:
        Option<unsafe extern "C" fn(obj: *mut c_void) -> ExiPyResult>,
    pub new_exception: Option<
        unsafe extern "C" fn(
            type_def: *const ExiPyTypeDef,
            argc: usize,
            argv: *const ExiPyVal,
        ) -> ExiPyResult,
    >,
    pub as_bytes: Option<
        unsafe extern "C" fn(obj: *mut c_void, out: *mut ExiPyVal) -> bool,
    >,
}

static HOST_OPS: std::sync::OnceLock<ExiPyHostOps> =
    std::sync::OnceLock::new();

/// Registers the host runtime operations table. Called once during
/// module initialization.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_py_register_host_ops(ops: *const ExiPyHostOps) {
    guard(|| unsafe {
        if !ops.is_null() {
            let _ = HOST_OPS.set(*ops);
        }
    })
}

/// Returns the registered host runtime operations table, if any.
pub fn host_ops() -> Option<&'static ExiPyHostOps> {
    HOST_OPS.get()
}

/// Heap-allocated UTF-8 string returned across the C FFI boundary.
#[repr(C)]
pub struct ExiPyStr {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

/// Frees a [`ExiPyStr`] previously returned by exi FFI functions.
///
/// # Safety
/// `s` must have been returned by a exi FFI function and not yet freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_py_str_free(s: ExiPyStr) {
    guard(|| unsafe {
        if !s.ptr.is_null() && s.cap > 0 {
            drop(alloc::vec::Vec::from_raw_parts(s.ptr, s.len, s.cap));
        }
    })
}
