//! Calls into Python: attributes, methods, dicts and exceptions.

use core::ffi::{CStr, c_void};
use core::mem::ManuallyDrop;

use crate::python::call::{cstr, guard};
use crate::python::ffi::{ExiPyTypeDef, host_ops};
use crate::python::value::{ExiPyVal, ExiPyValTag, PyError, PyResult};

/// Calls the host operation `$op`, or returns `RuntimeError`.
macro_rules! host {
    ($op:ident($($arg:expr),*)) => {{
        let Some(ops) = host_ops() else {
            return Err(PyError::runtime(c"host ops not registered"));
        };
        let Some(op) = ops.$op else {
            return Err(PyError::runtime(const {
                cstr(concat!(stringify!($op), " not available\0"))
            }));
        };
        // SAFETY: the adapter registered `op`, and the pointers come
        // from a `HostRef` or the adapter.
        unsafe { op($($arg),*) }.into_result()
    }};
}

/// Owned reference to a host Python/MicroPython object (`PyObject*`).
pub struct HostRef {
    ptr: *mut c_void,
}

impl HostRef {
    /// Wraps a borrowed host pointer, incrementing its reference count.
    fn from_borrowed(ptr: *mut c_void) -> Option<Self> {
        if ptr.is_null() {
            return None;
        }
        let ptr = unsafe { (host_ops()?.incref?)(ptr) };
        (!ptr.is_null()).then_some(Self { ptr })
    }

    /// Extracts a `HostRef` from a `ExiPyVal` (`PyObj` or `Obj`),
    /// taking the reference if the value owns one.
    pub fn from_val(val: &ExiPyVal) -> Option<Self> {
        match val.tag {
            ExiPyValTag::PyObj if val.cap != 0 && !val.ptr.is_null() => {
                Some(Self { ptr: val.ptr })
            }
            ExiPyValTag::PyObj => Self::from_borrowed(val.ptr),
            ExiPyValTag::Obj => Self::from_borrowed(val.len as *mut c_void),
            _ => None,
        }
    }

    /// Returns the raw host pointer (borrowed).
    pub fn as_ptr(&self) -> *mut c_void {
        self.ptr
    }

    /// Returns a borrowed `ExiPyVal` for passing to host callbacks.
    pub fn as_val(&self) -> ExiPyVal {
        ExiPyVal::pyobj(self.ptr, false)
    }
}

/// Gives the reference to whoever takes the value.
impl From<HostRef> for ExiPyVal {
    fn from(r: HostRef) -> Self {
        Self::pyobj(ManuallyDrop::new(r).ptr, true)
    }
}

impl From<&HostRef> for ExiPyVal {
    fn from(r: &HostRef) -> Self {
        r.clone().into()
    }
}

impl Clone for HostRef {
    fn clone(&self) -> Self {
        Self::from_borrowed(self.ptr).expect("host incref failed")
    }
}

impl Drop for HostRef {
    fn drop(&mut self) {
        if let Some(decref) = host_ops().and_then(|ops| ops.decref) {
            unsafe { decref(self.ptr) };
        }
    }
}

/// Calls a method on a host object. The result owns its reference.
pub fn call_method(obj: &HostRef, name: &CStr, args: &[ExiPyVal]) -> PyResult {
    host!(call_method(obj.ptr, name.as_ptr(), args.len(), args.as_ptr()))
}

/// Calls a method on a host object and drops its result.
pub fn notify(obj: &HostRef, name: &CStr, args: &[ExiPyVal]) -> PyResult<()> {
    call_method(obj, name, args).map(|val| drop(HostRef::from_val(&val)))
}

/// Checks if a host object has an attribute.
pub fn has_attr(obj: *mut c_void, name: &CStr) -> bool {
    host_ops()
        .and_then(|ops| ops.has_attr)
        .is_some_and(|f| unsafe { f(obj, name.as_ptr()) })
}

/// Gets an attribute from a host object. The result owns its reference.
pub fn get_attr(obj: *mut c_void, name: &CStr) -> PyResult {
    host!(get_attr(obj, name.as_ptr()))
}

/// Sets an attribute on a host object, taking the reference if `val`
/// owns one.
pub fn set_attr(obj: *mut c_void, name: &CStr, val: &ExiPyVal) -> PyResult {
    host!(set_attr(obj, name.as_ptr(), val))
}

/// `str(exc)`: the message its constructor stored, if it ran.
pub fn message(exc: *mut c_void) -> PyResult {
    if has_attr(exc, c"_msg") {
        return get_attr(exc, c"_msg");
    }
    Ok(ExiPyVal::static_str(""))
}

/// Creates a Python `dict` of `items`.
pub fn dict<K: Into<ExiPyVal>, V: Into<ExiPyVal>>(
    items: impl IntoIterator<Item = (K, V)>,
) -> PyResult<HostRef> {
    let dict = host!(new_dict())?;
    let dict = HostRef::from_val(&dict)
        .ok_or(PyError::runtime(c"failed to create dict"))?;
    for (key, val) in items {
        dict_set(&dict, &key.into(), &val.into())?;
    }
    Ok(dict)
}

fn dict_set(dict: &HostRef, key: &ExiPyVal, val: &ExiPyVal) -> PyResult {
    host!(dict_set(dict.ptr, key, val))
}

/// Calls `f` with each key and value of a Python `dict` until it
/// returns false. Anything else is a `TypeError`.
pub fn dict_foreach<F: FnMut(&ExiPyVal, &ExiPyVal) -> bool>(
    dict: &HostRef,
    mut f: F,
) -> PyResult {
    unsafe extern "C" fn each<F: FnMut(&ExiPyVal, &ExiPyVal) -> bool>(
        f: *mut c_void,
        key: *const ExiPyVal,
        val: *const ExiPyVal,
    ) -> bool {
        guard(|| unsafe { (*f.cast::<F>())(&*key, &*val) })
    }
    host!(dict_foreach(dict.ptr, each::<F>, (&raw mut f).cast()))
}

/// Creates a 2-tuple `(a, b)`.
pub fn new_tuple2(a: ExiPyVal, b: ExiPyVal) -> PyResult<HostRef> {
    let tuple = host!(new_tuple2(&a, &b))?;
    HostRef::from_val(&tuple)
        .ok_or(PyError::runtime(c"failed to create tuple"))
}

/// Extracts `(a, b)` from a value that is a Python 2-tuple.
pub fn tuple2_parts(val: &ExiPyVal) -> Option<(ExiPyVal, ExiPyVal)> {
    if val.tag != ExiPyValTag::PyObj || val.ptr.is_null() {
        return None;
    }
    let parts = host_ops()?.tuple2_parts?;
    let (mut a, mut b) = (ExiPyVal::NONE, ExiPyVal::NONE);
    unsafe { parts(val.ptr, &mut a, &mut b) }.then_some((a, b))
}

/// Returns `sys.stdout`.
pub fn get_stdout() -> PyResult<HostRef> {
    let out = host!(get_stdout())?;
    HostRef::from_val(&out).ok_or(PyError::runtime(c"sys.stdout unavailable"))
}

/// Makes a Python exception object the one a call ends with.
pub fn raise_obj(exc: *mut c_void) -> PyError {
    let raise = || host!(raise_obj(exc));
    raise().err().unwrap_or(PyError::runtime(c"exception not raised"))
}

/// Instantiates a registered exception type.
pub fn new_exception(
    type_def: &'static ExiPyTypeDef,
    args: &[ExiPyVal],
) -> PyResult {
    host!(new_exception(type_def, args.len(), args.as_ptr()))
}

/// Borrows the text or bytes of a host `str` or `bytes` object.
pub fn as_bytes_val(obj: &HostRef) -> Option<ExiPyVal> {
    let as_bytes = host_ops()?.as_bytes?;
    let mut out = ExiPyVal::NONE;
    unsafe { as_bytes(obj.ptr, &mut out) }.then_some(out)
}
