//! Start tags and the arguments that handlers take for them.

use alloc::string::String;
use alloc::vec::Vec;

use crate::Name;

use crate::python::dom::inner::qualified;
use crate::python::value::{ExiPyVal, PyResult};

use super::AttributesImpl::AttributesState;
use super::AttributesNSImpl;
use super::host::{HostRef, dict, new_tuple2};

/// An element whose attributes are still arriving.
pub(super) struct PendingStartTag {
    pub(super) name: TagName,
    pub(super) prefixes: Vec<String>,
    pub(super) attrs: Vec<(TagName, String)>,
}

/// A name in the forms that handlers take it in.
pub(super) struct TagName {
    pub(super) uri: String,
    pub(super) local: String,
    pub(super) qname: String,
}

impl TagName {
    pub(super) fn new(name: Name<'_>) -> Self {
        Self {
            uri: name.uri().into(),
            local: name.local_name().into(),
            qname: qualified(&name),
        }
    }

    /// The `(uri, localname)` tuple, with `None` for no namespace.
    pub(super) fn expanded(&self) -> PyResult<HostRef> {
        new_tuple2(or_none(&self.uri), self.local.as_str().into())
    }
}

/// `None` for an empty string.
pub(super) fn or_none(s: &str) -> ExiPyVal {
    Some(s).filter(|s| !s.is_empty()).into()
}

/// The `attrs` argument of `startElement`.
pub(super) fn attributes(attrs: &[(TagName, String)]) -> PyResult {
    let items = attrs.iter().map(|(n, v)| (n.qname.as_str(), v.as_str()));
    Ok(AttributesState::new(dict(items)?).into_object())
}

/// The `attrs` argument of `startElementNS`.
pub(super) fn attributes_ns(attrs: &[(TagName, String)]) -> PyResult {
    let names = attrs
        .iter()
        .map(|(n, _)| n.expanded())
        .collect::<PyResult<Vec<_>>>()?;
    let names = || names.iter().map(HostRef::as_val);
    let values = names().zip(attrs.iter().map(|(_, v)| v.as_str()));
    let qnames = names().zip(attrs.iter().map(|(n, _)| n.qname.as_str()));
    Ok(AttributesNSImpl::object(dict(values)?, Some(dict(qnames)?)))
}
