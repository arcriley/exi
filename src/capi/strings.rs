// src/capi/strings.rs
//
// C string table handles
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//

use super::*;

/// New global string tables; NULL config: defaults. NULL on a bad
/// config.
///
/// # Safety
///
/// `cfg` is NULL or points to an `exi_strings_config` of at least
/// `cfg->size` bytes.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     let t = exi_strings_new(null());                             // defaults
///     assert!(!t.is_null());
///     exi_strings_free(t);
///     let mut c = core::mem::zeroed::<exi_strings_config>();
///     c.size = core::mem::size_of::<exi_strings_config>() as u32;
///     c.hash_bits = 32;
///     let t = exi_strings_new(&c);
///     assert!(!t.is_null());
///     exi_strings_free(t);
///     c.hash_bits = 7;                                             // 16 or 32 only
///     assert!(exi_strings_new(&c).is_null());
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_strings_new(
    cfg: *const exi_strings_config,
) -> *mut exi_strings {
    guard(core::ptr::null_mut(), || {
        // SAFETY: the caller guarantees the pointer.
        let Some(c) = (unsafe { imp::read_optional(cfg) }) else {
            return core::ptr::null_mut();
        };
        let mut g = crate::strings::GlobalConfig::new();
        if let Some(c) = c {
            match c.hash_bits {
                0 | 16 => {}
                32 => g = g.hash_bits(32),
                _ => return core::ptr::null_mut(),
            }
            if c.chunk_bytes != 0 {
                g = g.chunk_bytes(c.chunk_bytes);
            }
            if c.max_bytes != 0 {
                g = g.max_bytes(c.max_bytes);
            }
            if c.max_strings != 0 {
                g = g.max_strings(
                    u32::try_from(c.max_strings).unwrap_or(u32::MAX),
                );
            }
        }
        match crate::strings::GlobalStrings::new(g) {
            Ok(strings) => Box::into_raw(Box::new(StringsObj {
                magic: MAGIC_STRINGS,
                strings,
            })) as *mut exi_strings,
            Err(_) => core::ptr::null_mut(),
        }
    })
}

/// # Safety
///
/// `s` is NULL or from `exi_strings_new`, and no reader or writer still
/// uses it.
///
/// ```
/// use exi::capi::*;
/// # #[allow(dead_code, unused_imports)] mod fixture { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/doctest/c_api.rs")); } use fixture::*; #[allow(unused_variables)] let byte = byte();
/// unsafe {
///     // Tables shared by two readers, freed after both.
///     let t = exi_strings_new(null());
///     let mut cfg = reader_config(&byte);
///     cfg.strings = t;
///     let (a, b) = (exi_reader_new(&cfg), exi_reader_new(&cfg));
///     exi_reader_free(a);
///     exi_reader_free(b);
///     exi_strings_free(t);
///     exi_strings_free(null_mut());                                // no-op
/// }
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exi_strings_free(s: *mut exi_strings) {
    let p = s as *mut StringsObj;
    // SAFETY: the caller guarantees NULL or a live handle.
    if let Some(o) = unsafe { p.as_mut() } {
        if o.magic == MAGIC_STRINGS {
            o.magic = 0;
            guard((), || {
                // SAFETY: from Box::into_raw in `exi_strings_new`.
                drop(unsafe { Box::from_raw(p) })
            });
        }
    }
}
