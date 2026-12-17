//! Table-driven C ABI descriptors for modules, types, methods, and
//! properties.
//!
//! Each Python module (`exi`, `exi.sax`, `exi.dom`)
//! and each exposed type (`Document`, `Element`, `Comment`,
//! `ProcessingInstruction`) exports static `#[repr(C)]` metadata tables
//! used by the CPython adapter.

use core::ffi::{c_char, c_void};
use core::ptr;
use core::slice;

use alloc::string::String;
use core::mem::ManuallyDrop;

/// Error / status codes mapped to Python exceptions by the runtime
/// adapter.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)] // Includes discriminants returned by the C adapter.
pub enum ExiPyErr {
    Ok = 0,
    TypeError = -1,
    ValueError = -2,
    KeyError = -3,
    IndexError = -4,
    MemoryError = -5,
    RuntimeError = -6,
    AttrError = -7,
    /// Host already has an active Python/MicroPython exception set.
    PyException = -8,
    SaxError = -9,
    SaxNotRecognized = -10,
    SaxNotSupported = -11,
    SaxReaderNotAvailable = -12,
}

/// Discriminant for [`ExiPyVal`].
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ExiPyValTag {
    None = 0,
    Bool = 1,
    Int = 2,
    /// UTF-8 string. On input `cap == 0` (borrowed); on output `cap >
    /// 0` or freed via `exi_py_str_free`.
    Str = 3,
    /// Raw bytes slice (borrowed on input, `cap == 0`).
    Bytes = 4,
    /// Opaque Rust handle described by `type_def`.
    Obj = 5,
    /// Streaming reader marker (e.g. `asyncio.StreamReader`).
    #[allow(dead_code)] // Set by the C adapter.
    Stream = 6,
    /// Opaque host object pointer (`PyObject*` in CPython). `cap == 1`
    /// if owned, `cap == 0` if borrowed.
    PyObj = 7,
    /// Omitted optional / keyword argument sentinel.
    Unset = 8,
}

/// Uniform C-ABI value passed across the Python/Rust boundary.
#[repr(C)]
#[derive(Copy, Clone)]
pub struct ExiPyVal {
    pub tag: ExiPyValTag,
    pub int_val: isize,
    pub ptr: *mut c_void,
    pub len: usize,
    pub cap: usize,
    pub type_def: *const ExiPyTypeDef,
}

impl ExiPyVal {
    /// Recognize handles allocated for this type or one of its
    /// subclasses.
    pub fn has_handle(&self, expected: &'static ExiPyTypeDef) -> bool {
        if self.tag != ExiPyValTag::Obj || self.ptr.is_null() {
            return false;
        }
        let mut ty = self.type_def;
        while !ty.is_null() {
            if core::ptr::eq(ty, expected) {
                return true;
            }
            // Object values carry descriptors from the static type
            // registry.
            ty = unsafe { (*ty).base_type };
        }
        false
    }

    /// Returns a `None` value.
    pub const fn none() -> Self {
        Self {
            tag: ExiPyValTag::None,
            int_val: 0,
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
            type_def: ptr::null(),
        }
    }

    /// Returns a boolean value.
    pub const fn bool(v: bool) -> Self {
        Self {
            tag: ExiPyValTag::Bool,
            int_val: if v { 1 } else { 0 },
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
            type_def: ptr::null(),
        }
    }

    /// Returns an integer value.
    pub const fn int(v: isize) -> Self {
        Self {
            tag: ExiPyValTag::Int,
            int_val: v,
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
            type_def: ptr::null(),
        }
    }

    /// Wraps an owned [`ExiPyStr`] for return to C.
    pub fn from_str(s: ExiPyStr) -> Self {
        Self {
            tag: ExiPyValTag::Str,
            int_val: 0,
            ptr: s.ptr.cast::<c_void>(),
            len: s.len,
            cap: s.cap,
            type_def: ptr::null(),
        }
    }

    /// Wraps an owned Rust object handle with its [`ExiPyTypeDef`].
    pub const fn obj(
        ptr: *mut c_void,
        type_def: &'static ExiPyTypeDef,
    ) -> Self {
        Self {
            tag: ExiPyValTag::Obj,
            int_val: 0,
            ptr,
            len: 0,
            cap: 0,
            type_def: type_def as *const ExiPyTypeDef,
        }
    }

    /// Wraps an opaque host object pointer (`PyObject*`).
    pub const fn pyobj(ptr: *mut c_void, owned: bool) -> Self {
        Self {
            tag: ExiPyValTag::PyObj,
            int_val: 0,
            ptr,
            len: 0,
            cap: if owned { 1 } else { 0 },
            type_def: ptr::null(),
        }
    }

    /// Wraps a borrowed static UTF-8 string (`cap == 0`).
    pub const fn static_str(s: &'static str) -> Self {
        Self {
            tag: ExiPyValTag::Str,
            int_val: 0,
            ptr: s.as_ptr() as *mut c_void,
            len: s.len(),
            cap: 0,
            type_def: ptr::null(),
        }
    }

    /// Borrows a UTF-8 or byte slice from an input `Str` or `Bytes`
    /// value.
    ///
    /// # Safety
    ///
    /// Caller must ensure `self.ptr` is valid for `self.len` bytes if
    /// non-null.
    pub unsafe fn as_bytes(&self) -> Option<&[u8]> {
        unsafe {
            match self.tag {
                ExiPyValTag::Str | ExiPyValTag::Bytes => {
                    if self.len == 0 {
                        Some(&[])
                    } else if self.ptr.is_null() {
                        None
                    } else {
                        Some(slice::from_raw_parts(
                            self.ptr.cast::<u8>(),
                            self.len,
                        ))
                    }
                }
                _ => None,
            }
        }
    }

    /// Borrows a `&str` if this value is `Str` or valid UTF-8 `Bytes`.
    ///
    /// # Safety
    ///
    /// Caller must ensure `self.ptr` is valid for `self.len` bytes if
    /// non-null.
    pub unsafe fn as_utf8(&self) -> Option<&str> {
        unsafe {
            let bytes = self.as_bytes()?;
            core::str::from_utf8(bytes).ok()
        }
    }
}

/// Uniform result returned by descriptor callbacks.
#[repr(C)]
pub struct ExiPyResult {
    pub err: ExiPyErr,
    pub msg: *const c_char,
    pub val: ExiPyVal,
}

impl ExiPyResult {
    /// Success with `None`.
    pub const fn ok_none() -> Self {
        Self { err: ExiPyErr::Ok, msg: ptr::null(), val: ExiPyVal::none() }
    }

    /// Success with a value.
    pub const fn ok(val: ExiPyVal) -> Self {
        Self { err: ExiPyErr::Ok, msg: ptr::null(), val }
    }

    /// Error with a static NUL-terminated message (`b"...\0"`).
    pub const fn err(err: ExiPyErr, msg: &'static [u8]) -> Self {
        Self { err, msg: msg.as_ptr().cast::<c_char>(), val: ExiPyVal::none() }
    }
}

/// What an export returns when its body panicked.
pub trait Panicked {
    fn panicked() -> Self;
}

impl Panicked for ExiPyResult {
    fn panicked() -> Self {
        Self::err(ExiPyErr::RuntimeError, b"internal error in libexi\0")
    }
}

impl Panicked for () {
    fn panicked() -> Self {}
}

/// Stops a dict iteration.
impl Panicked for bool {
    fn panicked() -> Self {
        false
    }
}

/// A length of -1 without an exception: Python raises `SystemError`.
impl Panicked for isize {
    fn panicked() -> Self {
        -1
    }
}

/// Runs an export's body, turning a panic into an error return.
///
/// A panic that reaches an `extern "C"` function aborts the process,
/// and with it the Python interpreter. The panic message still goes to
/// stderr. The C API does the same (`capi::imp`).
pub fn guard<T: Panicked>(body: impl FnOnce() -> T) -> T {
    std::panic::catch_unwind(core::panic::AssertUnwindSafe(body))
        .unwrap_or_else(|_| T::panicked())
}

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

    pub const fn from_bytes(b: &'static [u8]) -> Self {
        Self(b.as_ptr().cast::<c_char>())
    }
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

    pub const fn new(
        name: &'static [u8],
        doc: &'static [u8],
        func: ExiPyMethodFn,
    ) -> Self {
        Self {
            name: name.as_ptr().cast::<c_char>(),
            doc: doc.as_ptr().cast::<c_char>(),
            func: Some(func),
            kw_names: ptr::null(),
        }
    }

    pub const fn with_kwargs(
        name: &'static [u8],
        doc: &'static [u8],
        func: ExiPyMethodFn,
        kw_names: &'static [ExiPyKwName],
    ) -> Self {
        Self {
            name: name.as_ptr().cast::<c_char>(),
            doc: doc.as_ptr().cast::<c_char>(),
            func: Some(func),
            kw_names: kw_names.as_ptr(),
        }
    }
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
    pub const SENTINEL: Self =
        Self { name: ptr::null(), val: ExiPyVal::none() };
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
    crate::python::ffi::guard(|| unsafe {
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

impl ExiPyStr {
    pub(crate) fn from_string(s: String) -> Self {
        let mut bytes = ManuallyDrop::new(s.into_bytes());
        Self {
            ptr: bytes.as_mut_ptr(),
            len: bytes.len(),
            cap: bytes.capacity(),
        }
    }
}

/// Frees a [`ExiPyStr`] previously returned by exi FFI functions.
///
/// # Safety
/// `s` must have been returned by a exi FFI function and not yet freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_py_str_free(s: ExiPyStr) {
    crate::python::ffi::guard(|| unsafe {
        if !s.ptr.is_null() && s.cap > 0 {
            drop(alloc::vec::Vec::from_raw_parts(s.ptr, s.len, s.cap));
        }
    })
}
