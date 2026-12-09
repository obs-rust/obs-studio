//! Contiguous-slice SPSC ring buffer backed by an OS mirrored virtual-memory
//! mapping (`MirroredVm`) with automatic portable Bip-Buffer (`BipBuffer`)
//! fallback (`#6353`).
//!
//! - In `MirroredVm` mode, every read or write up to full capacity is a single
//!   contiguous `&[f32]` / `&mut [f32]` slice with zero wraparound branching
//!   and zero scratch copy.
//! - In `BipBuffer` mode (used automatically if page aliasing is unavailable or
//!   explicitly requested via [`ContiguousSpscFifo::new_bip_buffer`]), reads and
//!   writes still yield contiguous `&[f32]` / `&mut [f32]` slices without VM
//!   aliasing.
//! - Producer (`write_pos`) and consumer (`read_pos`) indices live on separate
//!   64-byte cache lines (`CachePadded`) to prevent false sharing.

use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicUsize, Ordering};

use crate::platform::MirroredMapping;

/// Aligns an atomic cursor to its own 64-byte cache line.
#[repr(align(64))]
struct CachePadded<T>(T);

/// Backing strategy selected for a [`ContiguousSpscFifo`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingBacking {
    /// OS-level adjacent virtual-memory mirrored mapping (zero wraparound split).
    MirroredVm,
    /// Portable Bip-Buffer fallback yielding contiguous slices without VM aliasing.
    BipBuffer,
}

enum Storage {
    Mirrored {
        mapping: MirroredMapping,
        mask: usize,
        read_pos: CachePadded<AtomicUsize>,
        write_pos: CachePadded<AtomicUsize>,
    },
    Bip {
        buf: Box<[UnsafeCell<f32>]>,
        capacity: usize,
        read: CachePadded<AtomicUsize>,
        write: CachePadded<AtomicUsize>,
        watermark: CachePadded<AtomicUsize>,
    },
}

// SAFETY: `Storage` enforces single-producer / single-consumer disjoint slice
// ownership through `Acquire` / `Release` atomic cursor handoffs.
unsafe impl Send for Storage {}
// SAFETY: see `Send`.
unsafe impl Sync for Storage {}

/// Lock-free single-producer single-consumer ring buffer exposing contiguous
/// `&[f32]` / `&mut [f32]` slices for zero-copy SIMD, DMA, and IPC handoff.
pub struct ContiguousSpscFifo {
    storage: Storage,
}

impl ContiguousSpscFifo {
    /// Creates a ring buffer backed by mirrored virtual memory when supported
    /// by the host OS, automatically falling back to a Bip-Buffer otherwise.
    #[must_use]
    pub fn new(min_frames: usize) -> Option<Self> {
        if min_frames == 0 {
            return None;
        }
        if let Some(mapping) = MirroredMapping::new(min_frames) {
            let cap = mapping.len_frames();
            debug_assert!(cap.is_power_of_two());
            return Some(Self {
                storage: Storage::Mirrored {
                    mapping,
                    mask: cap - 1,
                    read_pos: CachePadded(AtomicUsize::new(0)),
                    write_pos: CachePadded(AtomicUsize::new(0)),
                },
            });
        }
        Self::new_bip_buffer(min_frames)
    }

    /// Creates a ring buffer forced onto the portable Bip-Buffer fallback.
    #[must_use]
    pub fn new_bip_buffer(min_frames: usize) -> Option<Self> {
        if min_frames == 0 {
            return None;
        }
        // Add +1 sentinel slot so `write == read` unambiguously means empty,
        // and round to power of two for predictable alignment.
        let capacity = min_frames.checked_add(1)?.checked_next_power_of_two()?;
        if capacity > (isize::MAX as usize) / core::mem::size_of::<f32>() {
            return None;
        }
        let mut storage = Vec::with_capacity(capacity);
        storage.resize_with(capacity, || UnsafeCell::new(0.0f32));
        Some(Self {
            storage: Storage::Bip {
                buf: storage.into_boxed_slice(),
                capacity,
                read: CachePadded(AtomicUsize::new(0)),
                write: CachePadded(AtomicUsize::new(0)),
                watermark: CachePadded(AtomicUsize::new(capacity)),
            },
        })
    }

    /// Returns whether this ring uses mirrored virtual memory or Bip-Buffer fallback.
    #[must_use]
    pub const fn backing(&self) -> RingBacking {
        match self.storage {
            Storage::Mirrored { .. } => RingBacking::MirroredVm,
            Storage::Bip { .. } => RingBacking::BipBuffer,
        }
    }

    /// Returns whether the backing memory is pinned in physical RAM (`VirtualLock`/`mlock`).
    #[must_use]
    pub const fn is_memory_pinned(&self) -> bool {
        match &self.storage {
            Storage::Mirrored { mapping, .. } => mapping.is_pinned(),
            Storage::Bip { .. } => false,
        }
    }

    /// Usable frame capacity.
    #[must_use]
    pub const fn capacity(&self) -> usize {
        match &self.storage {
            Storage::Mirrored { mapping, .. } => mapping.len_frames(),
            Storage::Bip { capacity, .. } => *capacity - 1,
        }
    }

    /// Number of frames currently available to read.
    #[must_use]
    pub fn readable_frames(&self) -> usize {
        match &self.storage {
            Storage::Mirrored {
                mapping,
                read_pos,
                write_pos,
                ..
            } => {
                let w = write_pos.0.load(Ordering::Acquire);
                let r = read_pos.0.load(Ordering::Acquire);
                w.wrapping_sub(r).min(mapping.len_frames())
            }
            Storage::Bip {
                read,
                write,
                watermark,
                ..
            } => {
                let w = write.0.load(Ordering::Acquire);
                let r = read.0.load(Ordering::Acquire);
                if w >= r {
                    w - r
                } else {
                    let wm = watermark.0.load(Ordering::Acquire);
                    wm.saturating_sub(r) + w
                }
            }
        }
    }

    /// Number of frames that can currently be written without overwriting.
    #[must_use]
    pub fn writable_frames(&self) -> usize {
        self.capacity().saturating_sub(self.readable_frames())
    }

    /// Writes as many frames from `src` as fit in the ring buffer.
    pub fn write(&self, src: &[f32]) -> usize {
        if src.is_empty() {
            return 0;
        }
        match &self.storage {
            Storage::Mirrored {
                mapping,
                mask,
                read_pos,
                write_pos,
            } => {
                let cap = mapping.len_frames();
                let w = write_pos.0.load(Ordering::Relaxed);
                let r = read_pos.0.load(Ordering::Acquire);
                let used = w.wrapping_sub(r).min(cap);
                let free = cap - used;
                let to_write = src.len().min(free);
                if to_write == 0 {
                    return 0;
                }
                let start = w & *mask;
                // SAFETY: `[start..start + to_write)` lies inside the mirrored 2x mapping
                // and is disjoint from the consumer's `[r..w)` range.
                let dst = unsafe { mapping.slice_mut_at(start, to_write) };
                dst.copy_from_slice(&src[..to_write]);
                write_pos.0.store(w.wrapping_add(to_write), Ordering::Release);
                to_write
            }
            Storage::Bip { .. } => {
                let mut total = 0;
                while total < src.len() {
                    let remaining = &src[total..];
                    let wrote = self.write_contiguous(remaining.len(), |dst| {
                        let n = dst.len().min(remaining.len());
                        dst[..n].copy_from_slice(&remaining[..n]);
                        n
                    });
                    if wrote == 0 {
                        break;
                    }
                    total += wrote;
                }
                total
            }
        }
    }

    /// Invokes `f` with a single contiguous writable slice of up to `max_frames`
    /// and advances the write cursor by the number of frames returned by `f`.
    pub fn write_contiguous<F>(&self, max_frames: usize, mut f: F) -> usize
    where
        F: FnMut(&mut [f32]) -> usize,
    {
        if max_frames == 0 {
            return 0;
        }
        match &self.storage {
            Storage::Mirrored {
                mapping,
                mask,
                read_pos,
                write_pos,
            } => {
                let cap = mapping.len_frames();
                let w = write_pos.0.load(Ordering::Relaxed);
                let r = read_pos.0.load(Ordering::Acquire);
                let used = w.wrapping_sub(r).min(cap);
                let free = cap - used;
                let avail = max_frames.min(free);
                if avail == 0 {
                    return 0;
                }
                let start = w & *mask;
                // SAFETY: `[start..start + avail)` is exclusively owned by producer.
                let slice = unsafe { mapping.slice_mut_at(start, avail) };
                let written = f(slice).min(avail);
                if written > 0 {
                    write_pos.0.store(w.wrapping_add(written), Ordering::Release);
                }
                written
            }
            Storage::Bip {
                buf,
                capacity,
                read,
                write,
                watermark,
            } => {
                let cap = *capacity;
                let w = write.0.load(Ordering::Relaxed);
                let r = read.0.load(Ordering::Acquire);
                if w >= r {
                    let tail_space = if r == 0 {
                        cap.saturating_sub(w).saturating_sub(1)
                    } else {
                        cap.saturating_sub(w)
                    };
                    if tail_space > 0 && (tail_space >= max_frames || tail_space >= r.saturating_sub(1))
                    {
                        let avail = max_frames.min(tail_space);
                        // SAFETY: `[w..w + avail)` is disjoint from consumer `[r..w)` and
                        // `UnsafeCell<f32>` has the same layout as `f32`.
                        let slice = unsafe {
                            core::slice::from_raw_parts_mut(buf[w].get(), avail)
                        };
                        let written = f(slice).min(avail);
                        if written > 0 {
                            write.0.store(w + written, Ordering::Release);
                        }
                        written
                    } else {
                        // Wrap to index 0 (region B) while keeping 1-slot gap before `r`.
                        let head_space = r.saturating_sub(1);
                        if head_space == 0 {
                            return 0;
                        }
                        let avail = max_frames.min(head_space);
                        // SAFETY: `[0..avail)` is disjoint from consumer `[r..w)`.
                        let slice = unsafe {
                            core::slice::from_raw_parts_mut(buf[0].get(), avail)
                        };
                        let written = f(slice).min(avail);
                        if written > 0 {
                            // Publish `watermark = w` before wrapping `write` with Release.
                            watermark.0.store(w, Ordering::Relaxed);
                            write.0.store(written, Ordering::Release);
                        }
                        written
                    }
                } else {
                    // Already wrapped (`w < r`): writable range is `[w..r - 1)`.
                    let gap = r.saturating_sub(w).saturating_sub(1);
                    if gap == 0 {
                        return 0;
                    }
                    let avail = max_frames.min(gap);
                    // SAFETY: `[w..w + avail)` is strictly before `r` and disjoint from consumer.
                    let slice = unsafe {
                        core::slice::from_raw_parts_mut(buf[w].get(), avail)
                    };
                    let written = f(slice).min(avail);
                    if written > 0 {
                        write.0.store(w + written, Ordering::Release);
                    }
                    written
                }
            }
        }
    }

    /// Reads up to `dst.len()` frames into `dst`, zero-filling any trailing
    /// underrun frames. Returns the number of real frames read.
    pub fn read(&self, dst: &mut [f32]) -> usize {
        if dst.is_empty() {
            return 0;
        }
        let mut total = 0;
        while total < dst.len() {
            let remaining = dst.len() - total;
            let got = self.read_contiguous(remaining, |src| {
                dst[total..total + src.len()].copy_from_slice(src);
            });
            if got == 0 {
                break;
            }
            total += got;
        }
        if total < dst.len() {
            dst[total..].fill(0.0);
        }
        total
    }

    /// Invokes `f` with a single contiguous readable slice of up to `max_frames`
    /// and advances the read cursor by the slice's length.
    ///
    /// In [`RingBacking::MirroredVm`] mode, this delivers up to `min(max_frames, readable_frames())`
    /// in one single contiguous slice even across the physical wraparound boundary.
    pub fn read_contiguous<F>(&self, max_frames: usize, mut f: F) -> usize
    where
        F: FnMut(&[f32]),
    {
        if max_frames == 0 {
            return 0;
        }
        match &self.storage {
            Storage::Mirrored {
                mapping,
                mask,
                read_pos,
                write_pos,
            } => {
                let cap = mapping.len_frames();
                let r = read_pos.0.load(Ordering::Relaxed);
                let w = write_pos.0.load(Ordering::Acquire);
                let avail = w.wrapping_sub(r).min(cap);
                let to_read = avail.min(max_frames);
                if to_read == 0 {
                    return 0;
                }
                let start = r & *mask;
                // SAFETY: `[start..start + to_read)` was written before `write_pos` Release
                // and will not be overwritten until `read_pos` Release below.
                let slice = unsafe { mapping.slice_at(start, to_read) };
                f(slice);
                read_pos.0.store(r.wrapping_add(to_read), Ordering::Release);
                to_read
            }
            Storage::Bip {
                buf,
                read,
                write,
                watermark,
                ..
            } => {
                let r = read.0.load(Ordering::Relaxed);
                let w = write.0.load(Ordering::Acquire);
                if w >= r {
                    let avail = w - r;
                    let to_read = avail.min(max_frames);
                    if to_read == 0 {
                        return 0;
                    }
                    // SAFETY: `[r..r + to_read)` is exclusively readable by consumer.
                    let slice = unsafe {
                        core::slice::from_raw_parts(buf[r].get().cast_const(), to_read)
                    };
                    f(slice);
                    read.0.store(r + to_read, Ordering::Release);
                    to_read
                } else {
                    // `w < r`: producer stored `watermark` before updating `write` with Release.
                    let wm = watermark.0.load(Ordering::Relaxed);
                    if r >= wm {
                        let to_read = w.min(max_frames);
                        if to_read == 0 {
                            read.0.store(0, Ordering::Release);
                            return 0;
                        }
                        // SAFETY: `[0..to_read)` is exclusively readable by consumer.
                        let slice = unsafe {
                            core::slice::from_raw_parts(buf[0].get().cast_const(), to_read)
                        };
                        f(slice);
                        read.0.store(to_read, Ordering::Release);
                        to_read
                    } else {
                        let avail = wm - r;
                        let to_read = avail.min(max_frames);
                        // SAFETY: `[r..r + to_read)` is exclusively readable by consumer.
                        let slice = unsafe {
                            core::slice::from_raw_parts(buf[r].get().cast_const(), to_read)
                        };
                        f(slice);
                        let next_r = if r + to_read == wm { 0 } else { r + to_read };
                        read.0.store(next_r, Ordering::Release);
                        to_read
                    }
                }
            }
        }
    }

    /// Consumer-side clear of all buffered frames.
    pub fn clear(&self) {
        match &self.storage {
            Storage::Mirrored {
                read_pos,
                write_pos,
                ..
            } => {
                let w = write_pos.0.load(Ordering::Acquire);
                read_pos.0.store(w, Ordering::Release);
            }
            Storage::Bip { read, write, .. } => {
                let w = write.0.load(Ordering::Acquire);
                read.0.store(w, Ordering::Release);
            }
        }
    }
}
