//! Cache-line-padded, power-of-two, lock-free single-producer single-consumer
//! (SPSC) ring buffer for planar `f32` audio samples.

#![deny(unsafe_code)]

/// Lock-free SPSC audio sample ring buffer.
pub struct SpscFifo {
    _private: (),
}

impl SpscFifo {
    /// Creates a new SPSC FIFO able to hold at least `min_capacity` frames.
    pub fn new(_min_capacity: usize) -> Option<Self> {
        todo!("implement cache-line-padded power-of-two SPSC FIFO")
    }

    /// Usable frame capacity (always `>= min_capacity` and one less than the
    /// power-of-two backing buffer length, or full power-of-two with monotonic
    /// indices).
    pub fn capacity(&self) -> usize {
        todo!("implement capacity")
    }

    /// Number of frames currently available to read.
    pub fn readable_frames(&self) -> usize {
        todo!("implement readable_frames")
    }

    /// Number of frames that can currently be written without overwriting.
    pub fn writable_frames(&self) -> usize {
        todo!("implement writable_frames")
    }

    /// Writes `src` frames if space is available; returns number of frames written.
    pub fn write(&self, _src: &[f32]) -> usize {
        todo!("implement write")
    }

    /// Reads up to `dst.len()` frames, zero-filling any trailing underrun frames.
    /// Returns the number of real frames read from the ring.
    pub fn read(&self, _dst: &mut [f32]) -> usize {
        todo!("implement read")
    }

    /// Reads up to `frames` directly via a callback invoked on at most two
    /// contiguous chunks, avoiding an intermediate scratch buffer copy.
    pub fn read_chunks<F>(&self, _frames: usize, _f: F) -> usize
    where
        F: FnMut(usize, f32),
    {
        todo!("implement read_chunks")
    }

    /// Discards `frames` from the read side if available.
    pub fn discard(&self, _frames: usize) -> bool {
        todo!("implement discard")
    }

    /// Consumer-side clear of all buffered frames.
    pub fn clear(&self) {
        todo!("implement clear")
    }
}
