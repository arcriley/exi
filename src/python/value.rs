//! Values and errors passed between Python and Rust.
//!
//! C and Rust share the two `repr(C)` types, [`ExiPyVal`] and
//! [`ExiPyResult`]. Rust code returns [`PyResult`] and uses `?`;
//! [`Reply`] turns what it returns into an `ExiPyResult`.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::{CStr, c_char, c_void};
use core::mem::ManuallyDrop;
use core::ptr;
use core::slice;

use super::ffi::ExiPyTypeDef;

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
///
/// Only the C adapter and the functions here make one, so `ptr` is
/// valid for `len` bytes in a `Str` or `Bytes`, and `type_def` is in
/// the static type registry in an `Obj`.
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
    /// Python's `None`.
    pub const NONE: Self = Self {
        tag: ExiPyValTag::None,
        int_val: 0,
        ptr: ptr::null_mut(),
        len: 0,
        cap: 0,
        type_def: ptr::null(),
    };

    /// An argument the caller left out.
    pub const UNSET: Self = Self { tag: ExiPyValTag::Unset, ..Self::NONE };

    /// Returns an integer value.
    pub const fn int(v: isize) -> Self {
        Self { tag: ExiPyValTag::Int, int_val: v, ..Self::NONE }
    }

    /// Wraps a borrowed static UTF-8 string (`cap == 0`).
    pub const fn static_str(s: &'static str) -> Self {
        Self {
            tag: ExiPyValTag::Str,
            ptr: s.as_ptr() as *mut c_void,
            len: s.len(),
            ..Self::NONE
        }
    }

    /// Wraps `octets` for a call that ends before they do.
    pub const fn borrowed_bytes(octets: &[u8]) -> Self {
        Self {
            tag: ExiPyValTag::Bytes,
            ptr: octets.as_ptr() as *mut c_void,
            len: octets.len(),
            ..Self::NONE
        }
    }

    /// Gives `octets` to C, which frees them with `exi_py_str_free`.
    pub fn bytes(octets: Vec<u8>) -> Self {
        let mut octets = ManuallyDrop::new(octets);
        Self {
            tag: ExiPyValTag::Bytes,
            ptr: octets.as_mut_ptr().cast(),
            len: octets.len(),
            cap: octets.capacity(),
            ..Self::NONE
        }
    }

    /// Moves `state` into a new Python object of type `type_def`, whose
    /// `free_fn` must be `free::<T>`.
    pub fn object<T>(state: T, type_def: &'static ExiPyTypeDef) -> Self {
        Self {
            tag: ExiPyValTag::Obj,
            ptr: Box::into_raw(Box::new(state)).cast(),
            type_def,
            ..Self::NONE
        }
    }

    /// Wraps an opaque host object pointer (`PyObject*`).
    pub const fn pyobj(ptr: *mut c_void, owned: bool) -> Self {
        Self {
            tag: ExiPyValTag::PyObj,
            ptr,
            cap: owned as usize,
            ..Self::NONE
        }
    }

    /// Recognize handles allocated for this type or one of its
    /// subclasses.
    pub fn has_handle(&self, expected: &'static ExiPyTypeDef) -> bool {
        if self.tag != ExiPyValTag::Obj || self.ptr.is_null() {
            return false;
        }
        let mut ty = self.type_def;
        while !ty.is_null() {
            if ptr::eq(ty, expected) {
                return true;
            }
            // Object values carry descriptors from the static type
            // registry.
            ty = unsafe { (*ty).base_type };
        }
        false
    }

    /// Borrows the bytes of a `Str` or `Bytes` value.
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self.tag {
            ExiPyValTag::Str | ExiPyValTag::Bytes if self.len == 0 => {
                Some(&[])
            }
            ExiPyValTag::Str | ExiPyValTag::Bytes if !self.ptr.is_null() => {
                Some(unsafe {
                    slice::from_raw_parts(self.ptr.cast(), self.len)
                })
            }
            _ => None,
        }
    }

    /// Borrows a `&str` if this value is `Str` or valid UTF-8 `Bytes`.
    pub fn as_utf8(&self) -> Option<&str> {
        core::str::from_utf8(self.as_bytes()?).ok()
    }

    /// The value, unless the caller left it out.
    pub fn set(&self) -> Option<&Self> {
        (self.tag != ExiPyValTag::Unset).then_some(self)
    }

    /// The value, unless it is `None` or the caller left it out.
    pub fn given(&self) -> Option<&Self> {
        self.set().filter(|v| v.tag != ExiPyValTag::None)
    }

    /// The text of a string argument, or `TypeError(msg)`.
    pub fn text(&self, msg: &'static CStr) -> PyResult<&str> {
        self.as_utf8().ok_or(PyError::type_error(msg))
    }

    /// The text of a string argument that may be `None`.
    pub fn opt_text(&self, msg: &'static CStr) -> PyResult<Option<&str>> {
        self.given().map(|v| v.text(msg)).transpose()
    }

    /// An integer argument.
    pub fn integer(&self, msg: &'static CStr) -> PyResult<isize> {
        match self.tag {
            ExiPyValTag::Int => Ok(self.int_val),
            _ => Err(PyError::type_error(msg)),
        }
    }

    /// A `bool` or `int` argument, false when left out.
    pub fn flag(&self, msg: &'static CStr) -> PyResult<bool> {
        match self.tag {
            ExiPyValTag::Bool | ExiPyValTag::Int => Ok(self.int_val != 0),
            ExiPyValTag::Unset => Ok(false),
            _ => Err(PyError::type_error(msg)),
        }
    }
}

impl From<()> for ExiPyVal {
    fn from((): ()) -> Self {
        Self::NONE
    }
}

impl From<bool> for ExiPyVal {
    fn from(v: bool) -> Self {
        Self { tag: ExiPyValTag::Bool, int_val: v as isize, ..Self::NONE }
    }
}

impl From<isize> for ExiPyVal {
    fn from(v: isize) -> Self {
        Self::int(v)
    }
}

impl From<String> for ExiPyVal {
    fn from(s: String) -> Self {
        Self { tag: ExiPyValTag::Str, ..Self::bytes(s.into_bytes()) }
    }
}

impl From<&str> for ExiPyVal {
    fn from(s: &str) -> Self {
        String::from(s).into()
    }
}

impl<T: Into<ExiPyVal>> From<Option<T>> for ExiPyVal {
    fn from(v: Option<T>) -> Self {
        v.map_or(Self::NONE, Into::into)
    }
}

/// The Python exception a call ends with.
#[derive(Copy, Clone)]
pub struct PyError {
    pub err: ExiPyErr,
    pub msg: *const c_char,
}

/// What the functions behind the Python methods return.
pub type PyResult<T = ExiPyVal> = Result<T, PyError>;

impl PyError {
    pub const fn new(err: ExiPyErr, msg: &'static CStr) -> Self {
        Self { err, msg: msg.as_ptr() }
    }

    pub const fn type_error(msg: &'static CStr) -> Self {
        Self::new(ExiPyErr::TypeError, msg)
    }

    pub const fn runtime(msg: &'static CStr) -> Self {
        Self::new(ExiPyErr::RuntimeError, msg)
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
    /// Reads what a host operation returned.
    pub fn into_result(self) -> PyResult {
        match self.err {
            ExiPyErr::Ok => Ok(self.val),
            err => Err(PyError { err, msg: self.msg }),
        }
    }
}

/// What a function in a table may return.
pub trait Reply {
    fn reply(self) -> ExiPyResult;
}

impl<T: Into<ExiPyVal>> Reply for T {
    fn reply(self) -> ExiPyResult {
        ExiPyResult { err: ExiPyErr::Ok, msg: ptr::null(), val: self.into() }
    }
}

impl<T: Into<ExiPyVal>> Reply for PyResult<T> {
    fn reply(self) -> ExiPyResult {
        match self {
            Ok(v) => v.into().reply(),
            Err(PyError { err, msg }) => {
                ExiPyResult { err, msg, val: ExiPyVal::NONE }
            }
        }
    }
}
