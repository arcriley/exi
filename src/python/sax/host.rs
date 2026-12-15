use alloc::string::String;
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::python::ffi::ExiPyStr;
use crate::python::ffi::{
    ExiPyDictIterFn, ExiPyErr, ExiPyResult, ExiPyTypeDef, ExiPyVal,
    ExiPyValTag, host_ops,
};

/// Owned reference to a host Python/MicroPython object (`PyObject*`).
pub struct HostRef {
    ptr: *mut c_void,
}

impl HostRef {
    /// Wraps a borrowed host pointer, incrementing its reference count.
    pub fn from_borrowed(ptr: *mut c_void) -> Option<Self> {
        if ptr.is_null() {
            return None;
        }
        let ops = host_ops()?;
        let incref = ops.incref?;
        let p = unsafe { incref(ptr) };
        if p.is_null() { None } else { Some(Self { ptr: p }) }
    }

    /// Wraps an already-owned host pointer (transfers ownership without
    /// incref).
    pub fn from_owned(ptr: *mut c_void) -> Option<Self> {
        if ptr.is_null() { None } else { Some(Self { ptr }) }
    }

    /// Extracts a `HostRef` from a `ExiPyVal` (`PyObj` or `Obj`).
    pub fn from_val(val: &ExiPyVal) -> Option<Self> {
        match val.tag {
            ExiPyValTag::PyObj if !val.ptr.is_null() => {
                if val.cap != 0 {
                    Self::from_owned(val.ptr)
                } else {
                    Self::from_borrowed(val.ptr)
                }
            }
            ExiPyValTag::Obj if val.len != 0 => {
                Self::from_borrowed(val.len as *mut c_void)
            }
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

    /// Returns an owned `ExiPyVal` (incref'd) for returning to Python.
    pub fn to_owned_val(&self) -> ExiPyVal {
        if let Some(ops) = host_ops() {
            if let Some(incref) = ops.incref {
                let p = unsafe { incref(self.ptr) };
                return ExiPyVal::pyobj(p, true);
            }
        }
        ExiPyVal::none()
    }
}

impl Clone for HostRef {
    fn clone(&self) -> Self {
        Self::from_borrowed(self.ptr).expect("host incref failed")
    }
}

impl Drop for HostRef {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            if let Some(ops) = host_ops() {
                if let Some(decref) = ops.decref {
                    unsafe { decref(self.ptr) };
                }
            }
            self.ptr = ptr::null_mut();
        }
    }
}

/// Converts a Rust `String` into an owned `ExiPyVal` (`Str`).
pub fn string_to_val(s: String) -> ExiPyVal {
    ExiPyVal::from_str(ExiPyStr::from_string(s))
}

/// Converts a `&str` into an owned `ExiPyVal` (`Str`).
pub fn str_to_val(s: &str) -> ExiPyVal {
    string_to_val(String::from(s))
}

/// Calls a method on a host object. `name` must be NUL-terminated.
pub fn call_method(
    obj: *mut c_void,
    name: &'static [u8],
    args: &[ExiPyVal],
) -> ExiPyResult {
    let Some(ops) = host_ops() else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"host ops not registered\0",
        );
    };
    let Some(f) = ops.call_method else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"call_method not available\0",
        );
    };
    unsafe {
        f(obj, name.as_ptr().cast::<c_char>(), args.len(), args.as_ptr())
    }
}

/// Checks if a host object has an attribute. `name` must be
/// NUL-terminated.
pub fn has_attr(obj: *mut c_void, name: &'static [u8]) -> bool {
    let Some(ops) = host_ops() else {
        return false;
    };
    let Some(f) = ops.has_attr else {
        return false;
    };
    unsafe { f(obj, name.as_ptr().cast::<c_char>()) }
}

/// Gets an attribute from a host object. `name` must be NUL-terminated.
pub fn get_attr(obj: *mut c_void, name: &'static [u8]) -> ExiPyResult {
    let Some(ops) = host_ops() else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"host ops not registered\0",
        );
    };
    let Some(f) = ops.get_attr else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"get_attr not available\0",
        );
    };
    unsafe { f(obj, name.as_ptr().cast::<c_char>()) }
}

/// Sets an attribute on a host object. `name` must be NUL-terminated.
pub fn set_attr(
    obj: *mut c_void,
    name: &'static [u8],
    val: &ExiPyVal,
) -> ExiPyResult {
    let Some(ops) = host_ops() else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"host ops not registered\0",
        );
    };
    let Some(f) = ops.set_attr else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"set_attr not available\0",
        );
    };
    unsafe { f(obj, name.as_ptr().cast::<c_char>(), val) }
}

/// Creates a new empty Python `dict`.
pub fn new_dict() -> ExiPyResult {
    let Some(ops) = host_ops() else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"host ops not registered\0",
        );
    };
    let Some(f) = ops.new_dict else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"new_dict not available\0",
        );
    };
    unsafe { f() }
}

/// Sets `dict[key] = val`.
pub fn dict_set(
    dict: *mut c_void,
    key: &ExiPyVal,
    val: &ExiPyVal,
) -> ExiPyResult {
    let Some(ops) = host_ops() else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"host ops not registered\0",
        );
    };
    let Some(f) = ops.dict_set else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"dict_set not available\0",
        );
    };
    unsafe { f(dict, key, val) }
}

/// Iterates over a Python `dict`.
pub fn dict_foreach(
    dict: *mut c_void,
    cb: ExiPyDictIterFn,
    ctx: *mut c_void,
) -> ExiPyResult {
    let Some(ops) = host_ops() else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"host ops not registered\0",
        );
    };
    let Some(f) = ops.dict_foreach else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"dict_foreach not available\0",
        );
    };
    unsafe { f(dict, cb, ctx) }
}

/// Creates a 2-tuple `(a, b)`.
pub fn new_tuple2(a: &ExiPyVal, b: &ExiPyVal) -> ExiPyResult {
    let Some(ops) = host_ops() else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"host ops not registered\0",
        );
    };
    let Some(f) = ops.new_tuple2 else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"new_tuple2 not available\0",
        );
    };
    unsafe { f(a, b) }
}

/// Extracts `(a, b)` from a 2-tuple host object.
pub fn tuple2_parts(obj: *mut c_void) -> Option<(ExiPyVal, ExiPyVal)> {
    let ops = host_ops()?;
    let f = ops.tuple2_parts?;
    let mut a = ExiPyVal::none();
    let mut b = ExiPyVal::none();
    if unsafe { f(obj, &mut a, &mut b) } { Some((a, b)) } else { None }
}

/// Returns `sys.stdout`.
pub fn get_stdout() -> ExiPyResult {
    let Some(ops) = host_ops() else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"host ops not registered\0",
        );
    };
    let Some(f) = ops.get_stdout else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"get_stdout not available\0",
        );
    };
    unsafe { f() }
}

/// Raises a host exception object.
pub fn raise_obj(obj: *mut c_void) -> ExiPyResult {
    let Some(ops) = host_ops() else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"host ops not registered\0",
        );
    };
    let Some(f) = ops.raise_obj else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"raise_obj not available\0",
        );
    };
    unsafe { f(obj) }
}

/// Instantiates a registered exception type.
pub fn new_exception(
    type_def: &'static ExiPyTypeDef,
    args: &[ExiPyVal],
) -> ExiPyResult {
    let Some(ops) = host_ops() else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"host ops not registered\0",
        );
    };
    let Some(f) = ops.new_exception else {
        return ExiPyResult::err(
            ExiPyErr::RuntimeError,
            b"new_exception not available\0",
        );
    };
    unsafe { f(type_def, args.len(), args.as_ptr()) }
}

/// Extracts a borrowed `Str` or `Bytes` `ExiPyVal` from a host
/// `str`/`bytes` object.
pub fn as_bytes_val(obj: *mut c_void) -> Option<ExiPyVal> {
    let ops = host_ops()?;
    let f = ops.as_bytes?;
    let mut out = ExiPyVal::none();
    if unsafe { f(obj, &mut out) } { Some(out) } else { None }
}

/// Drops a `ExiPyResult`'s owned `PyObj` if present (ignoring return
/// value).
pub fn discard_result(res: ExiPyResult) -> ExiPyResult {
    if res.err != ExiPyErr::Ok {
        return res;
    }
    if res.val.tag == ExiPyValTag::PyObj
        && res.val.cap != 0
        && !res.val.ptr.is_null()
    {
        drop(HostRef::from_owned(res.val.ptr));
    } else if res.val.tag == ExiPyValTag::Str
        && res.val.cap > 0
        && !res.val.ptr.is_null()
    {
        unsafe {
            crate::python::ffi::exi_py_str_free(ExiPyStr {
                ptr: res.val.ptr.cast::<u8>(),
                len: res.val.len,
                cap: res.val.cap,
            });
        }
    }
    ExiPyResult::ok_none()
}
