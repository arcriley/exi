mod dom;
mod ffi;
mod sax;

use core::ffi::c_char;

use crate::python::ffi::{
    ExiPyConstDef, ExiPyMethodDef, ExiPyModuleDef, ExiPyModulePtr,
    ExiPyTypePtr,
};

static VERSION: &[u8] = concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes();

static DOC: &[u8] = b"XML and EXI SAX readers and DOM trees.\0";
static CREDITS: &[u8] =
    b"Copyright (C) 2010-2026 Arc Riley. Licensed under MIT OR Apache-2.0.\0";

/// Returns a null-terminated pointer to the static exi version string.
#[unsafe(no_mangle)]
pub extern "C" fn exi_py_version() -> *const c_char {
    VERSION.as_ptr().cast::<c_char>()
}

/// Returns a null-terminated pointer to the static exi package
/// docstring.
#[unsafe(no_mangle)]
pub extern "C" fn exi_py_doc() -> *const c_char {
    DOC.as_ptr().cast::<c_char>()
}

/// Returns a null-terminated pointer to the static exi credits string.
#[unsafe(no_mangle)]
pub extern "C" fn exi_py_credits() -> *const c_char {
    CREDITS.as_ptr().cast::<c_char>()
}

static METHODS: &[ExiPyMethodDef] = &[ExiPyMethodDef::SENTINEL];
static TYPES: &[ExiPyTypePtr] = &[ExiPyTypePtr::NULL];
static SUBMODULES: &[ExiPyModulePtr] = &[
    ExiPyModulePtr(&crate::python::sax::MODULE),
    ExiPyModulePtr(&crate::python::dom::MODULE),
    ExiPyModulePtr::NULL,
];
static CONSTANTS: &[ExiPyConstDef] = &[ExiPyConstDef::SENTINEL];

/// Root `exi` module descriptor.
pub static MODULE: ExiPyModuleDef = ExiPyModuleDef {
    name: b"exi\0".as_ptr().cast::<c_char>(),
    full_name: b"exi\0".as_ptr().cast::<c_char>(),
    doc: DOC.as_ptr().cast::<c_char>(),
    methods: METHODS.as_ptr(),
    types: TYPES.as_ptr(),
    submodules: SUBMODULES.as_ptr(),
    constants: CONSTANTS.as_ptr(),
};

/// Returns the root `exi` module descriptor.
#[unsafe(no_mangle)]
pub extern "C" fn exi_py_root_module() -> *const ExiPyModuleDef {
    &MODULE
}
