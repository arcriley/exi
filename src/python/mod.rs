//! The `exi` Python package. `python/cpython.c` builds it from the
//! tables that [`MODULE`] points to.

#[macro_use]
mod tables;
mod call;
mod dom;
mod ffi;
mod sax;
mod value;

use core::ffi::{CStr, c_char};

use call::cstr;
use ffi::{ExiPyModuleDef, ExiPyModulePtr};

static VERSION: &CStr = cstr(concat!(env!("CARGO_PKG_VERSION"), "\0"));

static DOC: &CStr = c"XML and EXI SAX readers and DOM trees.";
static CREDITS: &CStr =
    c"Copyright (C) 2010-2026 Arc Riley. Licensed under MIT OR Apache-2.0.";

/// Returns a null-terminated pointer to the static exi version string.
#[unsafe(no_mangle)]
pub extern "C" fn exi_py_version() -> *const c_char {
    VERSION.as_ptr()
}

/// Returns a null-terminated pointer to the static exi package
/// docstring.
#[unsafe(no_mangle)]
pub extern "C" fn exi_py_doc() -> *const c_char {
    DOC.as_ptr()
}

/// Returns a null-terminated pointer to the static exi credits string.
#[unsafe(no_mangle)]
pub extern "C" fn exi_py_credits() -> *const c_char {
    CREDITS.as_ptr()
}

static SUBMODULES: &[ExiPyModulePtr] = &[
    ExiPyModulePtr(&sax::MODULE),
    ExiPyModulePtr(&dom::MODULE),
    ExiPyModulePtr::NULL,
];

/// Root `exi` module descriptor.
pub static MODULE: ExiPyModuleDef = ExiPyModuleDef {
    submodules: SUBMODULES.as_ptr(),
    ..ExiPyModuleDef::new(c"exi", c"exi", DOC)
};

/// Returns the root `exi` module descriptor.
#[unsafe(no_mangle)]
pub extern "C" fn exi_py_root_module() -> *const ExiPyModuleDef {
    &MODULE
}
