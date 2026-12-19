//! The C functions behind the tables.
//!
//! A method, property or constructor is a plain Rust function that
//! takes its handle and arguments and returns a [`Reply`]. The macros
//! in `tables` write the `extern "C"` function around it, and call the
//! functions here. They check the argument count, borrow the handle,
//! and turn an error or a panic into a Python exception.

use alloc::boxed::Box;
use core::ffi::{CStr, c_void};

use super::value::{ExiPyResult, ExiPyVal, PyError, PyResult, Reply};

/// What an export returns when its body panicked.
pub trait Panicked {
    fn panicked() -> Self;
}

impl Panicked for ExiPyResult {
    fn panicked() -> Self {
        PyResult::<()>::Err(PyError::runtime(c"internal error in libexi"))
            .reply()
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

/// The first parameter of a function in a table, from the pointer C
/// passes.
pub trait Handle {
    /// # Safety
    ///
    /// `handle` must point to what the type's `new_fn` made, and
    /// nothing else may use it while a `&mut` lives.
    unsafe fn from_handle(handle: *mut c_void) -> Self;
}

impl<T> Handle for &T {
    unsafe fn from_handle(handle: *mut c_void) -> Self {
        unsafe { &*handle.cast() }
    }
}

impl<T> Handle for &mut T {
    unsafe fn from_handle(handle: *mut c_void) -> Self {
        unsafe { &mut *handle.cast() }
    }
}

/// For functions of a module and methods that ignore their object.
impl Handle for () {
    unsafe fn from_handle(_: *mut c_void) -> Self {}
}

/// For exceptions, whose handle is the Python object itself.
impl Handle for *mut c_void {
    unsafe fn from_handle(handle: *mut c_void) -> Self {
        handle
    }
}

/// Calls `f` with exactly `N` arguments, or returns `TypeError(count)`.
///
/// # Safety
///
/// `handle` as in [`Handle`]; `argv` points to `argc` values.
pub unsafe fn exact<H: Handle, const N: usize, R: Reply>(
    f: impl FnOnce(H, &[ExiPyVal; N]) -> R,
    count: &'static CStr,
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    guard(|| unsafe {
        // C passes null for no arguments.
        let args = if argc == 0 {
            &[]
        } else {
            core::slice::from_raw_parts(argv, argc)
        };
        let Ok(args) = args.try_into() else {
            return PyResult::<()>::Err(PyError::type_error(count)).reply();
        };
        f(H::from_handle(handle), args).reply()
    })
}

/// Calls `f` with `N` arguments, `Unset` for those the caller left out.
///
/// # Safety
///
/// As [`exact`].
pub unsafe fn padded<H: Handle, const N: usize, R: Reply>(
    f: impl FnOnce(H, &[ExiPyVal; N]) -> R,
    handle: *mut c_void,
    argc: usize,
    argv: *const ExiPyVal,
) -> ExiPyResult {
    guard(|| unsafe {
        let mut args = [ExiPyVal::UNSET; N];
        for (i, arg) in args.iter_mut().enumerate().take(argc) {
            *arg = *argv.add(i);
        }
        f(H::from_handle(handle), &args).reply()
    })
}

/// Drops the state of a Python object that held a `T`.
///
/// # Safety
///
/// `handle` is null or from [`ExiPyVal::object`] with the same `T`.
pub unsafe extern "C" fn free<T>(handle: *mut c_void) {
    guard(|| {
        if !handle.is_null() {
            drop(unsafe { Box::<T>::from_raw(handle.cast()) });
        }
    })
}

/// A handler method that does nothing with its arguments.
pub fn ignore<const N: usize>((): (), _: &[ExiPyVal; N]) {}

/// Checks at build time that `s` ends with its only NUL.
pub const fn cstr(s: &'static str) -> &'static CStr {
    match CStr::from_bytes_with_nul(s.as_bytes()) {
        Ok(s) => s,
        Err(_) => panic!("not a C string"),
    }
}
