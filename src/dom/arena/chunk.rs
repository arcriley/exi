// src/dom/arena/chunk.rs
//
// Chunks of memory
// Copyright © 2026 Arc Riley
//
// This file is free software and available for distribution by
// the terms of the Apache 2.0 or MIT licenses. Code contrubutions
// are welcome only if this notice remains unchanged clearly
// communicating that changes are made under these same conditions.
//
//! Blocks of memory, and the thread cache that keeps some.

use super::*;

/// Freed full-size chunks kept for the next documents on the thread.
///
/// Building a tree writes every byte of its chunks. Memory the
/// allocator has just returned to the system comes back as fresh pages,
/// and the kernel faults in and zeroes each one: for a 24 MiB tree that
/// costs more than parsing the document. Keeping freed chunks, as
/// mimalloc or jemalloc keep freed spans, lets the next document reuse
/// pages that are already mapped. At most [`CACHE_BYTES`] are kept per
/// thread; [`release_cache`] returns them.
#[cfg(feature = "std")]
mod cache {
    use super::MAX_CHUNK_BYTES;
    use core::alloc::Layout;
    use std::cell::RefCell;
    use std::vec::Vec;

    pub const CACHE_BYTES: usize = 32 << 20;

    struct Blocks(Vec<*mut u8>);

    impl Drop for Blocks {
        fn drop(&mut self) {
            free(&mut self.0);
        }
    }

    fn free(blocks: &mut Vec<*mut u8>) {
        let layout = Layout::from_size_align(MAX_CHUNK_BYTES, 8).unwrap();
        for p in blocks.drain(..) {
            // SAFETY: every cached block is a full-size block from the
            // global allocator, owned by the cache alone.
            unsafe { alloc::alloc::dealloc(p, layout) };
        }
    }

    std::thread_local! {
        static BLOCKS: RefCell<Blocks> = const { RefCell::new(Blocks(Vec::new())) };
    }

    pub fn take() -> Option<*mut u8> {
        BLOCKS.try_with(|b| b.borrow_mut().0.pop()).ok().flatten()
    }

    /// Keeps `p` if there is room; `false` when the caller must free
    /// it.
    pub fn give(p: *mut u8) -> bool {
        BLOCKS
            .try_with(|b| {
                let mut b = b.borrow_mut();
                if (b.0.len() + 1) * MAX_CHUNK_BYTES > CACHE_BYTES {
                    return false;
                }
                b.0.push(p);
                true
            })
            .unwrap_or(false)
    }

    pub fn release() {
        let _ = BLOCKS.try_with(|b| free(&mut b.borrow_mut().0));
    }
}

#[repr(C, align(8))]
pub(crate) struct ChunkHeader {
    /// Allocation length in `u64` words (header included).
    pub(super) cap_u64s: usize,
    /// Next bump offset in bytes from the start of the chunk.
    pub(super) pos: usize,
    /// Live nodes in this chunk across all documents.
    pub(super) live: u32,
    /// The arena that allocated this chunk while its document is
    /// alive, else null. Arenas live in a document's heap block and
    /// never move.
    pub(super) owner: *mut NodeArena,
}

pub(super) const HDR_BYTES: usize = size_of::<ChunkHeader>();

pub(super) const MAX_CHUNK_BYTES: usize = 256 * 1024;

const _: () = {
    assert!(HDR_BYTES.is_multiple_of(8));
    assert!(align_of::<ElemBox>() <= 8);
    assert!(align_of::<AttrBox>() <= 8);
    assert!(align_of::<NodeBox>() <= 8);
    assert!(size_of::<ElemBox>().is_multiple_of(8));
    assert!(size_of::<AttrBox>().is_multiple_of(8));
    assert!(size_of::<NodeBox>().is_multiple_of(8));
};

/// A block of `bytes` (a multiple of 8), 8-aligned and not zeroed.
/// Full-size blocks come from the thread's cache when it has one.
pub(super) fn block_alloc(bytes: usize) -> *mut u8 {
    #[cfg(feature = "std")]
    if bytes == MAX_CHUNK_BYTES {
        if let Some(p) = cache::take() {
            return p;
        }
    }
    let layout = Layout::from_size_align(bytes, 8).expect("arena chunk size");
    // SAFETY: `bytes > 0`.
    let p = unsafe { alloc::alloc::alloc(layout) };
    if p.is_null() {
        alloc::alloc::handle_alloc_error(layout);
    }
    p
}

/// Frees a block from [`block_alloc`]; full-size blocks go to the
/// thread's cache while it has room.
///
/// # Safety
///
/// `p` came from `block_alloc(bytes)` and is not used again.
pub(super) unsafe fn block_free(p: *mut u8, bytes: usize) {
    #[cfg(feature = "std")]
    if bytes == MAX_CHUNK_BYTES && cache::give(p) {
        return;
    }
    let layout = Layout::from_size_align(bytes, 8).expect("arena chunk size");
    // SAFETY: the caller's contract.
    unsafe { alloc::alloc::dealloc(p, layout) };
}

/// Returns the memory this thread keeps for building trees to the
/// allocator. A dropped document's large chunks (256 KiB each, up to
/// 32 MiB per thread) are kept for the next document, because reusing
/// mapped pages is faster than having the system fault in fresh ones.
///
/// ```
/// use exi::dom::Document;
/// # use exi::strings::{GlobalConfig, GlobalStrings};
/// # let strings = GlobalStrings::new(GlobalConfig::new())?;
/// let xml = format!("<r>{}</r>", "<e a='1'>text</e>".repeat(20_000));
/// drop(Document::parse_xml(&strings, xml.as_bytes())?); // its chunks are kept
/// exi::dom::release_cache();                          // and now freed
/// # Ok::<(), exi::Error>(())
/// ```
#[cfg(feature = "std")]
pub fn release_cache() {
    cache::release();
}

/// A chunk of at least `min_bytes`, not zeroed: every node is written
/// whole with `ptr::write` before anything reads it, so filling the
/// chunk first would only double the memory traffic of building a tree.
pub(super) fn alloc_chunk(
    min_bytes: usize,
    owner: *mut NodeArena,
) -> *mut ChunkHeader {
    let words = min_bytes.div_ceil(8);
    let hdr = block_alloc(words * 8) as *mut ChunkHeader;
    // SAFETY: `hdr` is freshly allocated with `words * 8 >= HDR_BYTES`
    // bytes and 8-byte alignment.
    unsafe {
        ptr::write(
            hdr,
            ChunkHeader { cap_u64s: words, pos: HDR_BYTES, live: 0, owner },
        );
    }
    hdr
}

/// # Safety
///
/// `hdr` came from [`alloc_chunk`], has `live == 0` and no owner, and
/// is never used again.
pub(super) unsafe fn free_chunk(hdr: *mut ChunkHeader) {
    // SAFETY: `hdr` came from `alloc_chunk`, `cap_u64s` words long.
    unsafe {
        let words = (*hdr).cap_u64s;
        block_free(hdr as *mut u8, words * 8);
    }
}

#[inline]
pub(super) unsafe fn chunk_contains(
    hdr: *mut ChunkHeader,
    p: *const RawCommon,
) -> bool {
    let start = hdr as usize;
    // SAFETY: `hdr` is a live chunk header.
    let end = start + unsafe { (*hdr).cap_u64s } * 8;
    let addr = p as usize;
    addr >= start + HDR_BYTES && addr < end
}
