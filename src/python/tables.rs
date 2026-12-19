//! Macros for the tables of methods and properties. They write the
//! `extern "C"` functions that the tables point to.
//!
//! | Arguments in a table | What the function takes |
//! |---|---|
//! | `(2)` | `&[ExiPyVal; 2]`; any other count is a `TypeError` |
//! | `(2, MSG)` | the same, with `MSG` as the text of the `TypeError` |
//! | `["a", "b"]` | `&[ExiPyVal; 2]` by position or keyword, `Unset` when left out |

/// `"name() takes N arguments"`.
macro_rules! count {
    ($name:literal 1) => {
        count!(@ $name, "1 argument")
    };
    ($name:literal $n:literal) => {
        count!(@ $name, $n, " arguments")
    };
    (@ $name:literal, $($text:literal),+) => {
        $crate::python::call::cstr(concat!(
            $name, "() takes ", $($text,)+ "\0"
        ))
    };
}

/// The names of keyword arguments, as C reads them.
macro_rules! keywords {
    ($($kw:literal),+) => {{
        const NAMES: &[$crate::python::ffi::ExiPyKwName] = &[
            $($crate::python::ffi::ExiPyKwName(
                $crate::python::call::cstr(concat!($kw, "\0")).as_ptr(),
            ),)+
            $crate::python::ffi::ExiPyKwName::NULL,
        ];
        NAMES.as_ptr()
    }};
}

/// Calls `$f` from a C function's `handle`, `argc` and `argv`.
macro_rules! forward {
    ($name:literal ($n:tt) $f:expr, $h:expr, $argc:expr, $argv:expr) => {
        $crate::python::call::exact::<_, $n, _>(
            $f, const { count!($name $n) }, $h, $argc, $argv,
        )
    };
    ($name:literal ($n:tt, $msg:expr)
     $f:expr, $h:expr, $argc:expr, $argv:expr) => {
        $crate::python::call::exact::<_, $n, _>($f, $msg, $h, $argc, $argv)
    };
    ($name:literal [$($kw:literal),+]
     $f:expr, $h:expr, $argc:expr, $argv:expr) => {
        $crate::python::call::padded::<_, { [$($kw),+].len() }, _>(
            $f, $h, $argc, $argv,
        )
    };
}

/// The C function for a method.
macro_rules! method {
    ($name:literal $args:tt => $f:expr) => {{
        unsafe extern "C" fn call(
            handle: *mut core::ffi::c_void,
            argc: usize,
            argv: *const $crate::python::value::ExiPyVal,
        ) -> $crate::python::value::ExiPyResult {
            unsafe { forward!($name $args $f, handle, argc, argv) }
        }
        call as $crate::python::ffi::ExiPyMethodFn
    }};
}

/// The C function for a constructor, `None` for a type that tells the
/// caller what to use instead.
macro_rules! constructor {
    ($name:literal $args:tt => $f:expr) => {{
        unsafe extern "C" fn call(
            argc: usize,
            argv: *const $crate::python::value::ExiPyVal,
        ) -> $crate::python::value::ExiPyResult {
            let none = core::ptr::null_mut();
            unsafe {
                forward!($name $args |(), args| $f(args), none, argc, argv)
            }
        }
        Some(call as $crate::python::ffi::ExiPyNewFn)
    }};
    (refuse $msg:expr) => {{
        unsafe extern "C" fn call(
            _argc: usize,
            _argv: *const $crate::python::value::ExiPyVal,
        ) -> $crate::python::value::ExiPyResult {
            use $crate::python::value::{PyError, PyResult, Reply};
            PyResult::<()>::Err(PyError::type_error($msg)).reply()
        }
        Some(call as $crate::python::ffi::ExiPyNewFn)
    }};
}

/// The C function for `f(handle)`: a property or `str()`.
macro_rules! getter {
    ($f:expr) => {{
        unsafe extern "C" fn call(
            handle: *const core::ffi::c_void,
        ) -> $crate::python::value::ExiPyResult {
            use $crate::python::{call, value::Reply};
            call::guard(|| unsafe {
                $f(call::Handle::from_handle(handle.cast_mut())).reply()
            })
        }
        Some(call as $crate::python::ffi::ExiPyGetPropFn)
    }};
}

/// The C function for `f(handle, value)`.
macro_rules! setter {
    ($f:expr) => {{
        unsafe extern "C" fn call(
            handle: *mut core::ffi::c_void,
            val: *const $crate::python::value::ExiPyVal,
        ) -> $crate::python::value::ExiPyResult {
            use $crate::python::value::{ExiPyErr, PyError, PyResult, Reply};
            $crate::python::call::guard(|| unsafe {
                // `del obj.name` passes null.
                let Some(val) = val.as_ref() else {
                    return PyResult::<()>::Err(PyError::new(
                        ExiPyErr::AttrError,
                        c"cannot delete attribute",
                    ))
                    .reply();
                };
                $f($crate::python::call::Handle::from_handle(handle), val)
                    .reply()
            })
        }
        Some(call as $crate::python::ffi::ExiPySetPropFn)
    }};
}

/// The C function for `obj[key]` or `key in obj`.
macro_rules! lookup {
    ($f:expr) => {{
        unsafe extern "C" fn call(
            handle: *const core::ffi::c_void,
            key: *const $crate::python::value::ExiPyVal,
        ) -> $crate::python::value::ExiPyResult {
            use $crate::python::{call, value::Reply};
            call::guard(|| unsafe {
                $f(call::Handle::from_handle(handle.cast_mut()), &*key).reply()
            })
        }
        Some(call as $crate::python::ffi::ExiPyGetItemFn)
    }};
}

/// The C function for `len(obj)`.
macro_rules! length {
    ($f:expr) => {{
        unsafe extern "C" fn call(handle: *const core::ffi::c_void) -> isize {
            use $crate::python::call;
            call::guard(|| unsafe {
                $f(call::Handle::from_handle(handle.cast_mut()))
            })
        }
        Some(call as $crate::python::ffi::ExiPyLenFn)
    }};
}

/// A table of methods: `"name"(count) => function, DOC;`.
macro_rules! methods {
    ($($name:literal $args:tt => $f:expr, $doc:expr;)*) => {
        &[
            $($crate::python::ffi::ExiPyMethodDef {
                name: $crate::python::call::cstr(concat!($name, "\0"))
                    .as_ptr(),
                doc: $doc.as_ptr(),
                func: Some(method!($name $args => $f)),
                kw_names: methods!(@keywords $args),
            },)*
            $crate::python::ffi::ExiPyMethodDef::SENTINEL,
        ]
    };
    (@keywords [$($kw:literal),+]) => { keywords!($($kw),+) };
    (@keywords $args:tt) => { core::ptr::null() };
}

/// A table of properties: `"name" => [get, set], DOC;`, where a
/// read-only property has no `set`.
macro_rules! props {
    ($($name:literal => [$get:expr $(, $set:expr)?], $doc:expr;)*) => {
        &[
            $(
                #[allow(clippy::needless_update)]
                $crate::python::ffi::ExiPyPropDef {
                    name: $crate::python::call::cstr(concat!($name, "\0"))
                        .as_ptr(),
                    doc: $doc.as_ptr(),
                    get: getter!($get),
                    $(set: setter!($set),)?
                    ..$crate::python::ffi::ExiPyPropDef::SENTINEL
                },
            )*
            $crate::python::ffi::ExiPyPropDef::SENTINEL,
        ]
    };
}
