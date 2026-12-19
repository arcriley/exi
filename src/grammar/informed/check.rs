// src/grammar/informed/check.rs
//
// Checks on grammars
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Rules for simple types and states.

use super::*;

pub(super) fn check_rep(
    rep: &Representation,
    all: &[(Option<OwnedName>, Representation)],
) -> Result<()> {
    let valid = |t: &SimpleTypeId| (t.0 as usize) < all.len();
    match rep {
        Representation::String { charset: Some(cs) }
            if cs.is_empty()
                || cs.len() > 255
                || !cs.windows(2).all(|w| w[0] < w[1]) =>
        {
            Err(schema_err(
                "restricted character set: 1 to 255 characters, sorted, no duplicates",
            ))
        }
        Representation::Integer(IntegerRep::Bounded { min, max })
            if min > max || (*max as i128 - *min as i128) >= 4096 =>
        {
            Err(schema_err(
                "bounded integer: min ≤ max and at most 4096 values",
            ))
        }
        Representation::List(item)
            if !valid(item)
                || matches!(
                    all[item.0 as usize].1,
                    Representation::List(_)
                ) =>
        {
            Err(schema_err("list item type: a simple type that is not a list"))
        }
        Representation::Enumeration { values, base }
            if values.is_empty() || !valid(base) =>
        {
            Err(schema_err(
                "enumeration: at least one value and a valid base type",
            ))
        }
        _ => Ok(()),
    }
}

pub(super) fn check_state(
    state: &[Prod],
    n_states: usize,
    b: &GrammarBuilder,
) -> Result<()> {
    if state.is_empty() {
        return Err(schema_err("a state with no productions"));
    }
    for (i, p) in state.iter().enumerate() {
        if p.next().is_some_and(|n| n as usize >= n_states) {
            return Err(schema_err(
                "a production names a state that does not exist",
            ));
        }
        match p {
            Prod::At { ty, .. } | Prod::Ch { ty, .. }
                if ty.0 as usize >= b.simple.len() =>
            {
                return Err(schema_err("unknown simple type"));
            }
            Prod::Se { element, .. }
                if element.0 as usize >= b.elements.len() =>
            {
                return Err(schema_err("unknown element declaration"));
            }
            _ => {}
        }
        if i == 0 {
            continue;
        }
        let ordered = match state[i - 1].code_order(p) {
            Ordering::Less => true,
            // Schema order; duplicates below.
            Ordering::Equal => {
                matches!(p, Prod::Se { .. } | Prod::SeUri { .. })
            }
            Ordering::Greater => false,
        };
        if !ordered {
            return Err(schema_err(
                "productions out of order, or a terminal given twice",
            ));
        }
    }
    for (i, p) in state.iter().enumerate() {
        for q in &state[..i] {
            let dup = match (q, p) {
                (Prod::Se { element: a, .. }, Prod::Se { element: c, .. }) => {
                    b.elements[a.0 as usize].0 == b.elements[c.0 as usize].0
                }
                (Prod::SeUri { uri: a, .. }, Prod::SeUri { uri: c, .. }) => {
                    a == c
                }
                _ => false,
            };
            if dup {
                return Err(schema_err("a terminal given twice"));
            }
        }
    }
    Ok(())
}
