//! Cache-line-padded, power-of-two, lock-free single-producer single-consumer
//! (SPSC) ring buffer for planar `f32` audio samples.
//!
//! Improvements over upstream `libobs/util/spsc-fifo.h`:
//! - Separate 64-byte cache lines (`CachePadded`) for `read_pos` and `write_pos`
//!   to eliminate producer/consumer false sharing on every audio block.
//! - Power-of-two backing buffer with bitmask indexing (`idx & mask`) instead of
//!   branchy capacity wraparound (`16385`).
//! - Monotonic wrapping indices with `Acquire`/`Release` ordering so the full
//!   power-of-two capacity is usable (no 1-slot waste).
//! - Direct chunked read (`read_chunks` / `read_batched`) so consumers like
//!   ASIO output format conversion and `monitoring-mix` avoid extra scratch copies.

#![deny(unsafe_code)]

use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

/// Aligns an atomic index to its own 64-byte cache line to avoid false sharing
/// between the audio producer thread and real-time consumer thread.
#[repr(align(64))]
struct CachePadded<T>(T);

/// Lock-free single-producer single-consumer ring buffer for `f32` audio samples.
pub struct SpscFifo {
    buf: Box<[AtomicU32]>,
    mask: usize,
    capacity: usize,
    read_pos: CachePadded<AtomicUsize>,
    write_pos: CachePadded<AtomicUsize>,
}

impl SpscFifo {
    /// Creates a new SPSC FIFO able to hold at least `min_capacity` frames.
    /// Returns `None` if `min_capacity == 0` or the rounded power-of-two overflows.
    #[must_use]
    pub fn new(min_capacity: usize) -> Option<Self> {
        if min_capacity == 0 {
            return None;
        }
        let capacity = min_capacity.checked_next_power_of_two()?;
        // Guard against absurd allocations that would exceed isize::MAX bytes.
        if capacity > (isize::MAX as usize) / core::mem::size_of::<AtomicU32>() {
            return None;
        }
        let mut storage = Vec::with_capacity(capacity);
        storage.resize_with(capacity, || AtomicU32::new(0));
        Some(Self {
            buf: storage.into_boxed_slice(),
            mask: capacity - 1,
            capacity,
            read_pos: CachePadded(AtomicUsize::new(0)),
            write_pos: CachePadded(AtomicUsize::new(0)),
        })
    }

    /// Usable frame capacity (always a power of two `>= min_capacity`).
    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Number of frames currently available to read.
    #[must_use]
    pub fn readable_frames(&self) -> usize {
        let write = self.write_pos.0.load(Ordering::Acquire);
        let read = self.read_pos.0.load(Ordering::Acquire);
        write.wrapping_sub(read).min(self.capacity)
    }

    /// Number of frames that can currently be written without overwriting.
    #[must_use]
    pub fn writable_frames(&self) -> usize {
        self.capacity.saturating_sub(self.readable_frames())
    }

    /// Writes as many frames from `src` as fit in the ring buffer.
    /// Returns the number of frames written (`0..=src.len()`).
    pub fn write(&self, src: &[f32]) -> usize {
        if src.is_empty() {
            return 0;
        }
        let write = self.write_pos.0.load(Ordering::Relaxed);
        let read = self.read_pos.0.load(Ordering::Acquire);
        let used = write.wrapping_sub(read).min(self.capacity);
        let free = self.capacity - used;
        let to_write = src.len().min(free);
        if to_write == 0 {
            return 0;
        }
        self.store_spans(write, &src[..to_write]);
        self.write_pos
            .0
            .store(write.wrapping_add(to_write), Ordering::Release);
        to_write
    }

    /// Writes all of `src` if it fits; otherwise drops the whole packet and
    /// returns `false` (matching upstream `spsc_fifo_write` drop-on-overflow).
    pub fn write_all(&self, src: &[f32]) -> bool {
        if src.is_empty() {
            return true;
        }
        let write = self.write_pos.0.load(Ordering::Relaxed);
        let read = self.read_pos.0.load(Ordering::Acquire);
        let used = write.wrapping_sub(read).min(self.capacity);
        let free = self.capacity - used;
        if src.len() > free {
            return false;
        }
        self.store_spans(write, src);
        self.write_pos
            .0
            .store(write.wrapping_add(src.len()), Ordering::Release);
        true
    }

    fn store_spans(&self, write: usize, src: &[f32]) {
        let start = write & self.mask;
        let first = src.len().min(self.capacity - start);
        for (slot, &sample) in self.buf[start..start + first]
            .iter()
            .zip(src[..first].iter())
        {
            slot.store(sample.to_bits(), Ordering::Relaxed);
        }
        let second = src.len() - first;
        if second > 0 {
            for (slot, &sample) in self.buf[..second].iter().zip(src[first..].iter()) {
                slot.store(sample.to_bits(), Ordering::Relaxed);
            }
        }
    }

    /// Reads up to `dst.len()` frames into `dst`, zero-filling any trailing
    /// underrun frames. Returns the number of real frames read from the ring.
    pub fn read(&self, dst: &mut [f32]) -> usize {
        if dst.is_empty() {
            return 0;
        }
        let read = self.read_pos.0.load(Ordering::Relaxed);
        let write = self.write_pos.0.load(Ordering::Acquire);
        let available = write.wrapping_sub(read).min(self.capacity);
        let to_read = available.min(dst.len());
        if to_read > 0 {
            let start = read & self.mask;
            let first = to_read.min(self.capacity - start);
            for (out, slot) in dst[..first]
                .iter_mut()
                .zip(self.buf[start..start + first].iter())
            {
                *out = f32::from_bits(slot.load(Ordering::Relaxed));
            }
            let second = to_read - first;
            if second > 0 {
                for (out, slot) in dst[first..to_read]
                    .iter_mut()
                    .zip(self.buf[..second].iter())
                {
                    *out = f32::from_bits(slot.load(Ordering::Relaxed));
                }
            }
            self.read_pos
                .0
                .store(read.wrapping_add(to_read), Ordering::Release);
        }
        if to_read < dst.len() {
            dst[to_read..].fill(0.0);
        }
        to_read
    }

    /// Reads up to `frames` directly via callback `f(frame_index, sample)` across
    /// at most two contiguous spans without copying through an intermediate buffer.
    /// Returns the number of frames consumed.
    pub fn read_chunks<F>(&self, frames: usize, mut f: F) -> usize
    where
        F: FnMut(usize, f32),
    {
        if frames == 0 {
            return 0;
        }
        let read = self.read_pos.0.load(Ordering::Relaxed);
        let write = self.write_pos.0.load(Ordering::Acquire);
        let available = write.wrapping_sub(read).min(self.capacity);
        let to_read = available.min(frames);
        if to_read == 0 {
            return 0;
        }
        let start = read & self.mask;
        let first = to_read.min(self.capacity - start);
        for (i, slot) in self.buf[start..start + first].iter().enumerate() {
            f(i, f32::from_bits(slot.load(Ordering::Relaxed)));
        }
        let second = to_read - first;
        if second > 0 {
            for (i, slot) in self.buf[..second].iter().enumerate() {
                f(first + i, f32::from_bits(slot.load(Ordering::Relaxed)));
            }
        }
        self.read_pos
            .0
            .store(read.wrapping_add(to_read), Ordering::Release);
        to_read
    }

    /// Reads up to `frames` in fixed-size stack batches (up to `N` samples at a
    /// time) and passes each contiguous `&[f32]` batch plus its output frame
    /// offset to `f`. Enables SIMD conversion directly out of the ring buffer
    /// without allocating or maintaining a full-block scratch buffer.
    pub fn read_batched<const N: usize, F>(&self, frames: usize, mut f: F) -> usize
    where
        F: FnMut(usize, &[f32]),
    {
        if frames == 0 || N == 0 {
            return 0;
        }
        let read = self.read_pos.0.load(Ordering::Relaxed);
        let write = self.write_pos.0.load(Ordering::Acquire);
        let available = write.wrapping_sub(read).min(self.capacity);
        let to_read = available.min(frames);
        if to_read == 0 {
            return 0;
        }

        let start = read & self.mask;
        let first = to_read.min(self.capacity - start);
        let second = to_read - first;
        let mut batch = [0.0f32; N];
        let mut out_offset = 0;

        for span in [&self.buf[start..start + first], &self.buf[..second]] {
            for chunk in span.chunks(N) {
                for (dst, slot) in batch[..chunk.len()].iter_mut().zip(chunk.iter()) {
                    *dst = f32::from_bits(slot.load(Ordering::Relaxed));
                }
                f(out_offset, &batch[..chunk.len()]);
                out_offset += chunk.len();
            }
        }

        self.read_pos
            .0
            .store(read.wrapping_add(to_read), Ordering::Release);
        to_read
    }

    /// Discards `frames` from the consumer side if at least `frames` are readable.
    pub fn discard(&self, frames: usize) -> bool {
        if frames == 0 || frames > self.capacity {
            return false;
        }
        let read = self.read_pos.0.load(Ordering::Relaxed);
        let write = self.write_pos.0.load(Ordering::Acquire);
        let available = write.wrapping_sub(read).min(self.capacity);
        if frames > available {
            return false;
        }
        self.read_pos
            .0
            .store(read.wrapping_add(frames), Ordering::Release);
        true
    }

    /// Consumer-side clear of all buffered frames.
    pub fn clear(&self) {
        let write = self.write_pos.0.load(Ordering::Acquire);
        self.read_pos.0.store(write, Ordering::Release);
    }
}
