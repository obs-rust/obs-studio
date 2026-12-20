//! Lock-free bounded SPSC async audio encoder worker (Refs #6559, Refs #6569).
//!
//! Offloads planar audio encoding from the real-time `audio-io: audio thread`
//! onto a dedicated per-encoder worker thread via a bounded, power-of-two SPSC
//! ring buffer:
//! - Producer (RT audio thread): never blocks on a mutex/condvar and never
//!   allocates after slot warm-up. Writes into its exclusively owned slot
//!   (`tail & mask`), publishes `tail + 1` with `Release`, and wakes the
//!   worker via `Thread::unpark()` only when the worker is parked. On ring
//!   overflow, drops the packet immediately and increments `dropped`.
//! - Consumer (worker thread): swaps its reusable local `AudioPacket` with
//!   slot `head & mask` in O(1), publishes `head + 1` with `Release` *before*
//!   running the encoder callback (freeing the slot immediately during slow
//!   encodes and holding zero locks across the callback), and parks using a
//!   `SeqCst` Dekker handshake when the ring is empty.
//! - Shutdown: `StopMode::Drain` encodes all already-enqueued packets before
//!   exiting; `StopMode::Abort` exits immediately without processing remaining
//!   queued packets. If `stop_and_join()` is called from inside the worker
//!   thread itself (e.g. `full_stop()` on an encode error), it returns the
//!   `JoinHandle` for deferred reaping on another thread rather than
//!   self-joining.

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
use obs_util::ffi::tsan;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering, fence};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle, Thread, ThreadId};

/// Default bounded ring capacity (64 packets ~= 1.36 s at 48 kHz / 1024 frames).
pub const DEFAULT_RING_CAPACITY: usize = 64;

const STOP_RUNNING: u8 = 0;
const STOP_DRAIN: u8 = 1;
const STOP_ABORT: u8 = 2;

/// Cache-line padded wrapper preventing false sharing between producer `tail`
/// and consumer `head`.
#[repr(align(64))]
struct CachePadded<T>(T);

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

struct RingInner {
    slots: Box<[Mutex<AudioPacket>]>,
    capacity: usize,
    mask: usize,
    head: CachePadded<AtomicUsize>,
    tail: CachePadded<AtomicUsize>,
    worker_parked: AtomicBool,
    stop_state: AtomicU8,
    enqueued: AtomicU64,
    processed: AtomicU64,
    dropped: AtomicU64,
}

impl RingInner {
    fn new(capacity: usize) -> Self {
        let cap = capacity.max(2).next_power_of_two();
        let mask = cap.wrapping_sub(1);
        let slots: Vec<Mutex<AudioPacket>> = (0..cap)
            .map(|_| Mutex::new(AudioPacket::default()))
            .collect();
        Self {
            slots: slots.into_boxed_slice(),
            capacity: cap,
            mask,
            head: CachePadded(AtomicUsize::new(0)),
            tail: CachePadded(AtomicUsize::new(0)),
            worker_parked: AtomicBool::new(false),
            stop_state: AtomicU8::new(STOP_RUNNING),
            enqueued: AtomicU64::new(0),
            processed: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
        }
    }
}

/// Runs the consumer side of the SPSC ring on the dedicated worker thread.
fn worker_loop<F>(inner: &RingInner, mut consumer: F)
where
    F: FnMut(&mut AudioPacket),
{
    let mut local_pkt = AudioPacket::default();

    loop {
        let stop = inner.stop_state.load(Ordering::Acquire);
        if stop == STOP_ABORT {
            break;
        }

        let head = inner.head.0.load(Ordering::Relaxed);
        let tail = inner.tail.0.load(Ordering::Acquire);
        if head != tail {
            let slot_idx = head & inner.mask;
            let swapped = if let Some(slot_mutex) = inner.slots.get(slot_idx) {
                if let Ok(mut guard) = slot_mutex.lock() {
                    // The packet changes hands under this lock: the producer
                    // filled it (and, for the first packet, freed the C input
                    // buffers) while holding it, and the buffer swapped back
                    // in is one this thread has finished with. TSan does not
                    // see a std `Mutex` (#7380).
                    tsan::acquire(slot_mutex);
                    core::mem::swap(&mut *guard, &mut local_pkt);
                    tsan::release(slot_mutex);
                    true
                } else {
                    false
                }
            } else {
                false
            };

            // Release the slot back to the producer *before* encoding so the
            // ring slot stays free during slow encode calls and no lock is
            // ever held across the consumer callback.
            inner.head.0.store(head.wrapping_add(1), Ordering::Release);

            if swapped {
                consumer(&mut local_pkt);
                inner.processed.fetch_add(1, Ordering::Relaxed);
            }
            continue;
        }

        if stop != STOP_RUNNING {
            break;
        }

        // Dekker handshake: publish parked=true with SeqCst before rechecking
        // tail and stop_state so producer's SeqCst fence never misses a wake.
        inner.worker_parked.store(true, Ordering::SeqCst);
        if inner.tail.0.load(Ordering::Acquire) != head
            || inner.stop_state.load(Ordering::Acquire) != STOP_RUNNING
        {
            inner.worker_parked.store(false, Ordering::Relaxed);
            continue;
        }

        thread::park();
        inner.worker_parked.store(false, Ordering::Relaxed);
    }
}

/// Dedicated per-encoder async audio worker backed by a bounded SPSC ring.
pub struct AudioEncoderWorker {
    inner: Arc<RingInner>,
    worker_thread: Thread,
    worker_tid: ThreadId,
    join_handle: Mutex<Option<JoinHandle<()>>>,
}

impl AudioEncoderWorker {
    /// Spawns a dedicated worker thread consuming packets from a bounded SPSC
    /// ring of at least `capacity` slots (rounded up to a power of two).
    pub fn spawn<F>(capacity: usize, consumer: F) -> io::Result<Self>
    where
        F: FnMut(&mut AudioPacket) + Send + 'static,
    {
        let inner = Arc::new(RingInner::new(capacity));
        let worker_inner = Arc::clone(&inner);
        let handle = thread::Builder::new()
            .name(String::from("audio-enc"))
            .spawn(move || worker_loop(&worker_inner, consumer))?;
        let worker_thread = handle.thread().clone();
        let worker_tid = worker_thread.id();
        Ok(Self {
            inner,
            worker_thread,
            worker_tid,
            join_handle: Mutex::new(Some(handle)),
        })
    }

    /// Lock-free producer enqueue on the RT audio thread. Never blocks on the
    /// consumer; drops the packet cleanly when the bounded ring is full.
    pub fn enqueue(
        &self,
        planes: usize,
        bytes_per_plane: usize,
        frames: u32,
        timestamp: u64,
        src: &[Option<&[u8]>],
    ) -> EnqueueResult {
        if self.inner.stop_state.load(Ordering::Acquire) != STOP_RUNNING {
            return EnqueueResult::Stopped;
        }

        let tail = self.inner.tail.0.load(Ordering::Relaxed);
        let head = self.inner.head.0.load(Ordering::Acquire);
        if tail.wrapping_sub(head) >= self.inner.capacity {
            self.inner.dropped.fetch_add(1, Ordering::Relaxed);
            fence(Ordering::SeqCst);
            if self.inner.worker_parked.load(Ordering::Acquire) {
                self.worker_thread.unpark();
            }
            return EnqueueResult::Full;
        }

        let slot_idx = tail & self.inner.mask;
        let Some(slot_mutex) = self.inner.slots.get(slot_idx) else {
            self.inner.dropped.fetch_add(1, Ordering::Relaxed);
            return EnqueueResult::Full;
        };
        let Ok(mut slot) = slot_mutex.try_lock() else {
            // SPSC invariant guarantees disjoint slot ownership; try_lock keeps
            // the producer strictly non-blocking even defensively.
            self.inner.dropped.fetch_add(1, Ordering::Relaxed);
            return EnqueueResult::Full;
        };
        // As in `worker_loop`: the slot lock orders this write after the
        // worker's last use of the buffer and before its next one (#7380).
        tsan::acquire(slot_mutex);
        slot.write_from_planes(planes, bytes_per_plane, frames, timestamp, src);
        tsan::release(slot_mutex);
        drop(slot);

        self.inner
            .tail
            .0
            .store(tail.wrapping_add(1), Ordering::Release);
        self.inner.enqueued.fetch_add(1, Ordering::Relaxed);

        fence(Ordering::SeqCst);
        if self.inner.worker_parked.load(Ordering::Acquire) {
            self.worker_thread.unpark();
        }
        EnqueueResult::Enqueued
    }

    /// Number of packets dropped due to ring overflow.
    #[must_use]
    pub fn dropped_packets(&self) -> u64 {
        self.inner.dropped.load(Ordering::Relaxed)
    }

    /// Number of packets accepted into the ring.
    #[must_use]
    pub fn enqueued_packets(&self) -> u64 {
        self.inner.enqueued.load(Ordering::Relaxed)
    }

    /// Number of packets processed by the consumer.
    #[must_use]
    pub fn processed_packets(&self) -> u64 {
        self.inner.processed.load(Ordering::Relaxed)
    }

    /// Thread ID of the worker thread.
    #[must_use]
    pub fn worker_thread_id(&self) -> ThreadId {
        self.worker_tid
    }

    /// Whether the caller is currently executing on this worker's thread.
    #[must_use]
    pub fn is_current_thread(&self) -> bool {
        thread::current().id() == self.worker_tid
    }

    /// Signals the worker to stop without joining.
    pub fn signal_stop(&self, mode: StopMode) {
        let code = match mode {
            StopMode::Drain => STOP_DRAIN,
            StopMode::Abort => STOP_ABORT,
        };
        self.inner.stop_state.fetch_max(code, Ordering::Release);
        fence(Ordering::SeqCst);
        self.worker_thread.unpark();
    }

    /// Stops and joins the worker thread. If called from inside the worker
    /// thread itself (e.g. `full_stop()` on an encode error), returns the
    /// `JoinHandle` so callers can reap it on another thread without
    /// self-joining.
    pub fn stop_and_join(&self, mode: StopMode) -> Option<JoinHandle<()>> {
        self.signal_stop(mode);
        let handle = self
            .join_handle
            .lock()
            .ok()
            .and_then(|mut slot| slot.take());
        let handle = handle?;
        if self.is_current_thread() {
            return Some(handle);
        }
        let _ = handle.join();
        None
    }
}

impl Drop for AudioEncoderWorker {
    fn drop(&mut self) {
        let _ = self.stop_and_join(StopMode::Abort);
    }
}
