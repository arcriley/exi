//! `escape`, `unescape` and `quoteattr` from `xml.sax.saxutils`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::python::value::{ExiPyVal, ExiPyValTag, PyResult};

use super::host::{HostRef, dict_foreach};

/// The replacements in an `entities` dict. Anything else has none.
fn entities(arg: &ExiPyVal) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if arg.tag != ExiPyValTag::PyObj {
        return out;
    }
    if let Some(dict) = HostRef::from_val(arg) {
        let _ = dict_foreach(&dict, |key, val| {
            if let (Some(key), Some(val)) = (key.as_utf8(), val.as_utf8()) {
                out.push((key.into(), val.into()));
            }
            true
        });
    }
    out
}

fn replace_all<S: AsRef<str>>(text: &str, pairs: &[(S, S)]) -> String {
    let mut out = String::from(text);
    for (from, to) in pairs {
        if !from.as_ref().is_empty() {
            out = out.replace(from.as_ref(), to.as_ref());
        }
    }
    out
}

const MARKUP: [(&str, &str); 3] =
    [("&", "&amp;"), ("<", "&lt;"), (">", "&gt;")];

pub(super) fn escape(
    (): (),
    [data, names]: &[ExiPyVal; 2],
) -> PyResult<String> {
    let data = data.text(c"escape() expected str")?;
    Ok(replace_all(&replace_all(data, &MARKUP), &entities(names)))
}

pub(super) fn unescape(
    (): (),
    [data, names]: &[ExiPyVal; 2],
) -> PyResult<String> {
    let data = data.text(c"unescape() expected str")?;
    // `&amp;` last, so that `&amp;lt;` stays `&lt;`.
    let markup = [("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")];
    Ok(replace_all(&replace_all(data, &entities(names)), &markup))
}

pub(super) fn quoteattr(
    (): (),
    [data, names]: &[ExiPyVal; 2],
) -> PyResult<String> {
    let data = data.text(c"quoteattr() expected str")?;
    let text = replace_all(&replace_all(data, &MARKUP), &entities(names));
    let space = [("\n", "&#10;"), ("\r", "&#13;"), ("\t", "&#9;")];
    let text = replace_all(&text, &space);
    Ok(match (text.contains('"'), text.contains('\'')) {
        (true, true) => format!("\"{}\"", text.replace('"', "&quot;")),
        (true, false) => format!("'{text}'"),
        (false, _) => format!("\"{text}\""),
    })
}
