// src/dom/arena/reuse.rs
//
// Freed and moved nodes
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Takes back the slots of freed nodes, and keeps count of nodes that
//! live in the chunks of another document.

use super::*;

impl NodeArena {
    pub(super) fn find_chunk(
        &self,
        p: *const RawCommon,
    ) -> Option<(*mut ChunkHeader, bool)> {
        // Check owned chunks in reverse (recent allocations are most
        // likely).
        for &hdr in self.chunks.iter().rev() {
            // SAFETY: every chunk in `chunks` is live.
            if unsafe { chunk_contains(hdr, p) } {
                return Some((hdr, true));
            }
        }
        for &(hdr, _) in self.foreign.iter().rev() {
            // SAFETY: every chunk in `foreign` is live while
            // referenced.
            if unsafe { chunk_contains(hdr, p) } {
                return Some((hdr, false));
            }
        }
        None
    }

    /// Releases a single arena-allocated node slot (called by
    /// `free_raw` after its heap payload has already been dropped).
    ///
    /// # Safety
    ///
    /// `p` is a live non-DTD node owned by this document, whose
    /// external heap payload has already been dropped, and is never
    /// read again.
    pub unsafe fn free_slot(&mut self, p: *mut RawCommon) {
        // SAFETY: `p` is a live node in this arena.
        unsafe {
            let kind = (*p).r#type;
            debug_assert_ne!(kind, EXI_DTD_NODE);
            let Some((hdr, owned)) = self.find_chunk(p) else {
                return;
            };
            (*hdr).live -= 1;
            let owner = if owned {
                self
            } else {
                self.leave_foreign(hdr);
                let owner = (*hdr).owner;
                if owner.is_null() {
                    if (*hdr).live == 0 {
                        free_chunk(hdr);
                    }
                    return;
                }
                // The owner takes the slot back to reuse: documents are
                // not `Send`, so it is on this thread.
                &mut *owner
            };
            owner.reuse(kind, p, hdr);
        }
    }

    /// Lists the free slot `p` of kind `kind` in this arena's chunk
    /// `hdr`.
    pub(super) fn reuse(
        &mut self,
        kind: ExiElementType,
        p: *mut RawCommon,
        hdr: *mut ChunkHeader,
    ) {
        match kind {
            EXI_ELEMENT_NODE => self.free_elem.push((p.cast(), hdr)),
            EXI_ATTRIBUTE_NODE => self.free_attr.push((p.cast(), hdr)),
            _ => self.free_node.push((p.cast(), hdr)),
        }
    }

    /// Records that `p` (a non-DTD node) moved from `from` into `to`.
    ///
    /// # Safety
    ///
    /// `p` is a live arena-allocated node currently owned by `from`.
    pub unsafe fn transfer_node(
        from: &mut NodeArena,
        to: &mut NodeArena,
        p: *const RawCommon,
    ) {
        let Some((hdr, owned)) = from.find_chunk(p) else {
            return;
        };
        if owned {
            from.adopted_out = true;
        } else {
            from.leave_foreign(hdr);
        }
        if to.chunks.contains(&hdr) {
            return;
        }
        match to.foreign.iter_mut().find(|(h, _)| *h == hdr) {
            Some((_, n)) => *n += 1,
            None => to.foreign.push((hdr, 1)),
        }
    }

    /// One node of this document in the foreign chunk `hdr` is gone.
    pub(super) fn leave_foreign(&mut self, hdr: *mut ChunkHeader) {
        if let Some(i) = self.foreign.iter().position(|(h, _)| *h == hdr) {
            self.foreign[i].1 -= 1;
            if self.foreign[i].1 == 0 {
                self.foreign.swap_remove(i);
            }
        }
    }
}
