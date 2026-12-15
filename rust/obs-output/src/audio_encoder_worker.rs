//! Lock-free bounded SPSC async audio encoder worker (Refs #6559, Refs #6569).
//!
//! RED baseline stub: executes consumer synchronously on the caller's thread
//! until the GREEN lock-free SPSC worker replaces it.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use crate::encoder_receive_audio::MAX_AV_PLANES;
use std::io;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::thread::{self, JoinHandle, ThreadId};

/// Default bounded ring capacity (64 packets ~= 1.36 s at 48 kHz / 1024 frames).
pub const DEFAULT_RING_CAPACITY: usize = 64;

/// Result of attempting to enqueue one planar audio packet onto the worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnqueueResult {
    /// Packet accepted into the SPSC ring.
    Enqueued,
    /// Ring is full; packet dropped without blocking the RT audio thread.
    Full,
    /// Worker has been stopped and no longer accepts packets.
    Stopped,
}

/// How the worker stops when detached from its audio encoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopMode {
    /// Process all already-enqueued packets before exiting.
    Drain,
    /// Exit immediately without processing remaining queued packets.
    Abort,
}

/// One planar audio packet copied from `audio-io` for async encoding.
#[derive(Debug, Default)]
pub struct AudioPacket {
    /// Contiguous planar storage (`planes * bytes_per_plane` bytes).
    pub data: Vec<u8>,
    /// Active plane count (`1..=MAX_AV_PLANES`).
    pub planes: usize,
    /// Byte length of each plane (`frames * blocksize`).
    pub bytes_per_plane: usize,
    /// Bitmask of non-null input planes (bit `p` set when plane `p` was present).
    pub plane_present: u8,
    /// Frame count of the incoming `audio_data` packet.
    pub frames: u32,
    /// Original nanosecond timestamp of the incoming `audio_data` packet.
    pub timestamp: u64,
}

impl AudioPacket {
    /// Returns the immutable byte slice for `plane` when present.
    #[must_use]
    pub fn plane_bytes(&self, plane: usize) -> Option<&[u8]> {
        if plane >= self.planes || plane >= MAX_AV_PLANES {
            return None;
        }
        let bit = 1u8.checked_shl(u32::try_from(plane).ok()?)?;
        if self.plane_present & bit == 0 {
            return None;
        }
        let start = plane.checked_mul(self.bytes_per_plane)?;
        let end = start.checked_add(self.bytes_per_plane)?;
        self.data.get(start..end)
    }

    /// Copies planar audio bytes into this packet, reusing its allocation.
    pub fn write_from_planes(
        &mut self,
        planes: usize,
        bytes_per_plane: usize,
        frames: u32,
        timestamp: u64,
        src: &[Option<&[u8]>],
    ) {
        let clamped_planes = planes.min(MAX_AV_PLANES).min(src.len());
        self.planes = clamped_planes;
        self.bytes_per_plane = bytes_per_plane;
        self.frames = frames;
        self.timestamp = timestamp;
        self.plane_present = 0;
        self.data.clear();

        let total = clamped_planes.saturating_mul(bytes_per_plane);
        if self.data.capacity() < total {
            self.data.reserve(total.saturating_sub(self.data.len()));
        }

        for (idx, plane_opt) in src.iter().take(clamped_planes).enumerate() {
            let bit = u32::try_from(idx)
                .ok()
                .and_then(|shift| 1u8.checked_shl(shift))
                .unwrap_or(0);
            if let Some(bytes) = plane_opt {
                self.plane_present |= bit;
                let copy_len = bytes.len().min(bytes_per_plane);
                if let Some(prefix) = bytes.get(..copy_len) {
                    self.data.extend_from_slice(prefix);
                }
                let pad = bytes_per_plane.saturating_sub(copy_len);
                if pad > 0 {
                    self.data.resize(self.data.len().saturating_add(pad), 0);
                }
            } else {
                self.data
                    .resize(self.data.len().saturating_add(bytes_per_plane), 0);
            }
        }
    }
}

type ConsumerFn = Box<dyn FnMut(&mut AudioPacket) + Send + 'static>;

/// Baseline synchronous stub (RED): runs `consumer` inline on the producer
/// thread with no background worker or SPSC ring.
pub struct AudioEncoderWorker {
    consumer: Mutex<(ConsumerFn, AudioPacket)>,
    creator_tid: ThreadId,
    stop_state: AtomicU8,
    enqueued: AtomicU64,
    processed: AtomicU64,
    dropped: AtomicU64,
}

impl AudioEncoderWorker {
    /// Spawns a worker (RED baseline stub: synchronous inline execution).
    pub fn spawn<F>(_capacity: usize, consumer: F) -> io::Result<Self>
    where
        F: FnMut(&mut AudioPacket) + Send + 'static,
    {
        Ok(Self {
            consumer: Mutex::new((Box::new(consumer), AudioPacket::default())),
            creator_tid: thread::current().id(),
            stop_state: AtomicU8::new(0),
            enqueued: AtomicU64::new(0),
            processed: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
        })
    }

    /// Enqueues one packet (RED baseline stub: executes inline synchronously).
    pub fn enqueue(
        &self,
        planes: usize,
        bytes_per_plane: usize,
        frames: u32,
        timestamp: u64,
        src: &[Option<&[u8]>],
    ) -> EnqueueResult {
        if self.stop_state.load(Ordering::Acquire) != 0 {
            return EnqueueResult::Stopped;
        }
        let Ok(mut guard) = self.consumer.lock() else {
            return EnqueueResult::Stopped;
        };
        let (consumer, packet) = &mut *guard;
        packet.write_from_planes(planes, bytes_per_plane, frames, timestamp, src);
        self.enqueued.fetch_add(1, Ordering::Relaxed);
        consumer(packet);
        self.processed.fetch_add(1, Ordering::Relaxed);
        EnqueueResult::Enqueued
    }

    /// Number of packets dropped due to ring overflow.
    #[must_use]
    pub fn dropped_packets(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Number of packets accepted into the ring.
    #[must_use]
    pub fn enqueued_packets(&self) -> u64 {
        self.enqueued.load(Ordering::Relaxed)
    }

    /// Number of packets processed by the consumer.
    #[must_use]
    pub fn processed_packets(&self) -> u64 {
        self.processed.load(Ordering::Relaxed)
    }

    /// Thread ID of the worker thread.
    #[must_use]
    pub fn worker_thread_id(&self) -> ThreadId {
        self.creator_tid
    }

    /// Whether the caller is currently executing on this worker's thread.
    #[must_use]
    pub fn is_current_thread(&self) -> bool {
        thread::current().id() == self.creator_tid
    }

    /// Signals the worker to stop without joining.
    pub fn signal_stop(&self, mode: StopMode) {
        let code = match mode {
            StopMode::Drain => 1,
            StopMode::Abort => 2,
        };
        self.stop_state.fetch_max(code, Ordering::Release);
    }

    /// Stops and joins the worker thread, returning the handle if called from
    /// inside the worker thread itself (so callers can defer reaping without
    /// self-join deadlock).
    pub fn stop_and_join(&self, mode: StopMode) -> Option<JoinHandle<()>> {
        self.signal_stop(mode);
        None
    }
}
