use core::ffi::CStr;

use crate::python::call::free;
use crate::python::ffi::{ExiPyMethodDef, ExiPyTypeDef};
use crate::python::value::ExiPyVal;

static DOC: &CStr = c"EntityResolver()

Basic interface for resolving external entities.

>>> import exi.sax
>>> r = exi.sax.EntityResolver()
>>> r.resolveEntity(None, 'http://example.com/a.dtd')
'http://example.com/a.dtd'
";

static RESOLVE_DOC: &CStr = c"resolveEntity(publicId, systemId)

Resolve the system identifier of an entity.

>>> import exi.sax
>>> exi.sax.EntityResolver().resolveEntity('-//test', 'test.dtd')
'test.dtd'
";

static METHODS: &[ExiPyMethodDef] = methods! {
    "resolveEntity"(2) => |(), [_, system_id]| *system_id, RESOLVE_DOC;
};

/// Type descriptor for `exi.sax.EntityResolver`.
pub static TYPE_DEF: ExiPyTypeDef = ExiPyTypeDef {
    new_fn: constructor!("EntityResolver"(0) => |_| ExiPyVal::object((), &TYPE_DEF)),
    free_fn: Some(free::<()>),
    methods: METHODS.as_ptr(),
    ..ExiPyTypeDef::new(c"EntityResolver", c"exi.sax.EntityResolver", DOC)
};
