// tests/support/capi.rs
//
// C header test helpers
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use std::path::Path;

/// The ABI declarations and exports in a module and its private files.
/// The public DOM module has its own header and test.
pub fn module_source(path: &Path) -> String {
    let source = std::fs::read_to_string(path).unwrap();
    let dir = if path.ends_with("mod.rs") {
        path.parent().unwrap().to_owned()
    } else {
        path.with_extension("")
    };
    let mut all = source.clone();
    for line in source.lines() {
        if let Some(name) =
            line.strip_prefix("mod ").and_then(|s| s.strip_suffix(';'))
        {
            all.push_str(&module_source(&dir.join(format!("{name}.rs"))));
        }
    }
    all
}
