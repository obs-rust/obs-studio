//! Contiguous-slice SPSC ring buffer (mirrored VM ring with Bip-Buffer fallback).
//!
//! RED stub for #6353 — implementation follows in the GREEN commit.

#![deny(unsafe_code)]

/// Backing strategy selected for a [`ContiguousSpscFifo`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingBacking {
    /// OS-level adjacent virtual-memory mirrored mapping (zero wraparound split).
    MirroredVm,
    /// Portable Bip-Buffer fallback yielding contiguous slices without VM aliasing.
    BipBuffer,
}

/// Lock-free single-producer single-consumer ring buffer exposing contiguous
/// `&[f32]` / `&mut [f32]` slices for zero-copy SIMD, DMA, and IPC handoff.
pub struct ContiguousSpscFifo {
    backing: RingBacking,
}

impl ContiguousSpscFifo {
    /// Creates a ring buffer backed by mirrored virtual memory when supported
    /// by the host OS, automatically falling back to a Bip-Buffer otherwise.
    #[must_use]
    pub fn new(min_frames: usize) -> Option<Self> {
        if min_frames == 0 {
            return None;
        }
        Some(Self {
            backing: RingBacking::BipBuffer,
        })
    }

    /// Creates a ring buffer forced onto the portable Bip-Buffer fallback.
    #[must_use]
    pub fn new_bip_buffer(min_frames: usize) -> Option<Self> {
        if min_frames == 0 {
            return None;
        }
        Some(Self {
            backing: RingBacking::BipBuffer,
        })
    }

    #[must_use]
    pub const fn backing(&self) -> RingBacking {
        self.backing
    }

    #[must_use]
    pub fn capacity(&self) -> usize {
        0
    }

    #[must_use]
    pub fn readable_frames(&self) -> usize {
        0
    }

    #[must_use]
    pub fn writable_frames(&self) -> usize {
        0
    }

    pub fn write(&self, _src: &[f32]) -> usize {
        0
    }

    pub fn read(&self, dst: &mut [f32]) -> usize {
        dst.fill(0.0);
        0
    }

    /// Invokes `f` with a single contiguous readable slice of up to `max_frames`
    /// and advances the read cursor by the consumed frame count.
    pub fn read_contiguous<F>(&self, _max_frames: usize, mut f: F) -> usize
    where
        F: FnMut(&[f32]),
    {
        f(&[]);
        0
    }

    /// Invokes `f` with a single contiguous writable slice of up to `max_frames`
    /// and advances the write cursor by the number of frames returned by `f`.
    pub fn write_contiguous<F>(&self, _max_frames: usize, mut f: F) -> usize
    where
        F: FnMut(&mut [f32]) -> usize,
    {
        let _ = f(&mut []);
        0
    }

    pub fn clear(&self) {}
}
