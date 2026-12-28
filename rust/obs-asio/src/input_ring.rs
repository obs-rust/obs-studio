//! Lock-free multi-channel SPSC input capture ring and buffer-start timestamp
//! helpers for decoupling `obs_source_output_audio()` off the real-time ASIO
//! `bufferSwitch` / `bufferSwitchTimeInfo` hardware interrupt callback (#8112).

#![deny(unsafe_code)]

use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use obs_audio_monitoring::spsc_fifo::SpscFifo;

use crate::MAX_DEVICE_CHANNELS;

/// Aligns an atomic index to its own 64-byte cache line to avoid false sharing
/// between the real-time ASIO producer and the non-RT consumer thread.
#[repr(align(64))]
struct CachePadded<T>(T);

/// Metadata for one drained chunk of planar `f32` audio from [`AsioInputRing`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrainedInputChunk {
    pub frames: u32,
    pub sample_rate: u32,
    pub active_mask: u64,
    pub timestamp_ns: u64,
}

/// Converts `frames` at `sample_rate` Hz to nanoseconds using overflow-free
/// 128-bit integer arithmetic (matching `util_mul_div64(frames, 1e9, sample_rate)`).
/// Returns `0` if `sample_rate == 0`.
#[must_use]
pub const fn frames_to_ns(frames: u64, sample_rate: u32) -> u64 {
    if sample_rate == 0 {
        return 0;
    }
    ((frames as u128).saturating_mul(1_000_000_000u128) / (sample_rate as u128)) as u64
}

/// Computes the buffer-start timestamp by subtracting the captured block
/// duration (`frames / sample_rate`) from the callback arrival / PLL timestamp
/// with saturating subtraction at `0`.
#[must_use]
pub const fn buffer_start_timestamp_ns(
    callback_end_ts_ns: u64,
    frames: u32,
    sample_rate: u32,
) -> u64 {
    callback_end_ts_ns.saturating_sub(frames_to_ns(frames as u64, sample_rate))
}

struct MetaSlot {
    frames: AtomicU32,
    sample_rate: AtomicU32,
    active_mask: AtomicU64,
    timestamp_ns: AtomicU64,
}

impl MetaSlot {
    fn zeroed() -> Self {
        Self {
            frames: AtomicU32::new(0),
            sample_rate: AtomicU32::new(0),
            active_mask: AtomicU64::new(0),
            timestamp_ns: AtomicU64::new(0),
        }
    }
}

/// Lock-free multi-channel SPSC input capture ring bridging the real-time ASIO
/// callback (single producer) and a non-RT OBS input consumer thread (single consumer).
///
/// Each active hardware input channel writes planar `f32` samples into its own
/// cache-line-padded [`SpscFifo`], synchronized with a power-of-two SPSC metadata
/// ring storing `(frames, active_mask, timestamp_ns, sample_rate)` per callback
/// block. Recording `active_mask` per block keeps channels strictly phase-aligned
/// even as OBS sources dynamically change channel routing or mute state, while
/// skipping inactive channels on the RT thread.
pub struct AsioInputRing {
    channels: Vec<SpscFifo>,
    meta_slots: Box<[MetaSlot]>,
    meta_mask: usize,
    meta_read: CachePadded<AtomicUsize>,
    meta_write: CachePadded<AtomicUsize>,
    overruns: AtomicU64,
    overrun_frames: AtomicU64,
    // Consumer-only state (accessed exclusively by the single consumer thread).
    rem_frames: AtomicU32,
    rem_mask: AtomicU64,
    rem_sample_rate: AtomicU32,
    rem_base_ts_ns: AtomicU64,
    rem_offset_frames: AtomicU32,
    last_emitted_ts_ns: AtomicU64,
    has_emitted: AtomicBool,
}

impl AsioInputRing {
    /// Creates an input capture ring for `input_channels` hardware inputs
    /// (clamped to [`MAX_DEVICE_CHANNELS`]) with at least `min_capacity_frames`
    /// frames of headroom per channel.
    #[must_use]
    pub fn new(input_channels: usize, min_capacity_frames: usize) -> Option<Self> {
        if input_channels == 0 || min_capacity_frames == 0 {
            return None;
        }
        let count = input_channels.min(MAX_DEVICE_CHANNELS);
        let mut channels = Vec::with_capacity(count);
        for _ in 0..count {
            channels.push(SpscFifo::new(min_capacity_frames)?);
        }
        let fifo_cap = channels[0].capacity();
        let meta_cap = fifo_cap.clamp(16, 1024).checked_next_power_of_two()?;
        let mut slots = Vec::with_capacity(meta_cap);
        slots.resize_with(meta_cap, MetaSlot::zeroed);
        Some(Self {
            channels,
            meta_slots: slots.into_boxed_slice(),
            meta_mask: meta_cap - 1,
            meta_read: CachePadded(AtomicUsize::new(0)),
            meta_write: CachePadded(AtomicUsize::new(0)),
            overruns: AtomicU64::new(0),
            overrun_frames: AtomicU64::new(0),
            rem_frames: AtomicU32::new(0),
            rem_mask: AtomicU64::new(0),
            rem_sample_rate: AtomicU32::new(0),
            rem_base_ts_ns: AtomicU64::new(0),
            rem_offset_frames: AtomicU32::new(0),
            last_emitted_ts_ns: AtomicU64::new(0),
            has_emitted: AtomicBool::new(false),
        })
    }

    /// Number of hardware input channels managed by this ring.
    #[must_use]
    pub fn input_channels(&self) -> usize {
        self.channels.len()
    }

    /// Usable per-channel frame capacity.
    #[must_use]
    pub fn capacity_frames(&self) -> usize {
        self.channels.first().map_or(0, SpscFifo::capacity)
    }

    fn record_overrun(&self, frames: usize) {
        self.overruns.fetch_add(1, Ordering::Relaxed);
        self.overrun_frames
            .fetch_add(frames as u64, Ordering::Relaxed);
    }

    /// Producer-side (RT callback) non-blocking push of one planar `f32` block.
    ///
    /// Returns `true` if the block was enqueued, or `false` on overrun or invalid
    /// input (in which case no partial channel writes occur and overrun counters
    /// are incremented on overflow).
    pub fn push_planar(
        &self,
        planes: &[&[f32]],
        frames: usize,
        active_mask: u64,
        timestamp_ns: u64,
        sample_rate: u32,
    ) -> bool {
        if frames == 0 {
            return false;
        }
        let Ok(frames_u32) = u32::try_from(frames) else {
            return false;
        };

        let ch_count = self.channels.len();
        let valid_bits = if ch_count >= 64 {
            u64::MAX
        } else {
            (1u64 << ch_count) - 1
        };
        let mut effective_mask = active_mask & valid_bits;

        // Validate every active channel has a slice of at least `frames` samples.
        for (ch, plane) in planes.iter().enumerate().take(ch_count) {
            if ((effective_mask >> ch) & 1) != 0 && plane.len() < frames {
                return false;
            }
        }
        if planes.len() < ch_count {
            let plane_bits = if planes.len() >= 64 {
                u64::MAX
            } else {
                (1u64 << planes.len()) - 1
            };
            effective_mask &= plane_bits;
        }

        // Check metadata ring space first.
        let mw = self.meta_write.0.load(Ordering::Relaxed);
        let mr = self.meta_read.0.load(Ordering::Acquire);
        if mw.wrapping_sub(mr) >= self.meta_slots.len() {
            self.record_overrun(frames);
            return false;
        }

        // All-or-nothing check across every active channel FIFO so channels
        // never get out of phase on overrun.
        if effective_mask != 0 {
            for (ch, fifo) in self.channels.iter().enumerate() {
                if ((effective_mask >> ch) & 1) != 0 && fifo.writable_frames() < frames {
                    self.record_overrun(frames);
                    return false;
                }
            }
            for (ch, fifo) in self.channels.iter().enumerate() {
                if ((effective_mask >> ch) & 1) != 0 {
                    let wrote = fifo.write_all(&planes[ch][..frames]);
                    debug_assert!(wrote, "pre-checked SPSC FIFO write_all cannot fail");
                }
            }
        }

        let slot = &self.meta_slots[mw & self.meta_mask];
        slot.frames.store(frames_u32, Ordering::Relaxed);
        slot.sample_rate.store(sample_rate, Ordering::Relaxed);
        slot.active_mask.store(effective_mask, Ordering::Relaxed);
        slot.timestamp_ns.store(timestamp_ns, Ordering::Relaxed);
        self.meta_write
            .0
            .store(mw.wrapping_add(1), Ordering::Release);
        true
    }

    /// Consumer-side (non-RT thread) bounded drain of up to `max_frames` frames
    /// into `out_planes`, returning chunk metadata with monotonically advancing
    /// timestamps. Returns `None` when no data is available.
    pub fn drain_chunk(
        &self,
        out_planes: &mut [&mut [f32]],
        max_frames: usize,
    ) -> Option<DrainedInputChunk> {
        if max_frames == 0 {
            return None;
        }

        let mut rem = self.rem_frames.load(Ordering::Relaxed);
        if rem == 0 {
            let mr = self.meta_read.0.load(Ordering::Relaxed);
            let mw = self.meta_write.0.load(Ordering::Acquire);
            if mr == mw {
                return None;
            }
            let slot = &self.meta_slots[mr & self.meta_mask];
            rem = slot.frames.load(Ordering::Relaxed);
            let mask = slot.active_mask.load(Ordering::Relaxed);
            let base_ts = slot.timestamp_ns.load(Ordering::Relaxed);
            let rate = slot.sample_rate.load(Ordering::Relaxed);
            self.meta_read
                .0
                .store(mr.wrapping_add(1), Ordering::Release);
            if rem == 0 {
                return None;
            }
            self.rem_frames.store(rem, Ordering::Relaxed);
            self.rem_mask.store(mask, Ordering::Relaxed);
            self.rem_sample_rate.store(rate, Ordering::Relaxed);
            self.rem_base_ts_ns.store(base_ts, Ordering::Relaxed);
            self.rem_offset_frames.store(0, Ordering::Relaxed);
        }

        let mask = self.rem_mask.load(Ordering::Relaxed);
        let rate = self.rem_sample_rate.load(Ordering::Relaxed);
        let base_ts = self.rem_base_ts_ns.load(Ordering::Relaxed);
        let offset = self.rem_offset_frames.load(Ordering::Relaxed);
        let to_drain = (rem as usize).min(max_frames);

        if mask != 0 {
            for (ch, fifo) in self.channels.iter().enumerate() {
                if ((mask >> ch) & 1) == 0 {
                    continue;
                }
                if let Some(dst) = out_planes.get_mut(ch)
                    && dst.len() >= to_drain
                {
                    let read = fifo.read(&mut dst[..to_drain]);
                    debug_assert_eq!(read, to_drain);
                } else {
                    let discarded = fifo.discard(to_drain);
                    debug_assert!(discarded);
                }
            }
        }

        let raw_ts = base_ts.saturating_add(frames_to_ns(u64::from(offset), rate));
        let has_emitted = self.has_emitted.load(Ordering::Relaxed);
        let prev_ts = self.last_emitted_ts_ns.load(Ordering::Relaxed);
        let ts = if has_emitted && raw_ts <= prev_ts {
            prev_ts.saturating_add(1)
        } else {
            raw_ts
        };
        self.last_emitted_ts_ns.store(ts, Ordering::Relaxed);
        self.has_emitted.store(true, Ordering::Relaxed);

        let to_drain_u32 = to_drain as u32;
        self.rem_frames
            .store(rem.saturating_sub(to_drain_u32), Ordering::Relaxed);
        self.rem_offset_frames
            .store(offset.saturating_add(to_drain_u32), Ordering::Relaxed);

        Some(DrainedInputChunk {
            frames: to_drain_u32,
            sample_rate: rate,
            active_mask: mask,
            timestamp_ns: ts,
        })
    }

    /// Atomically reads and resets `(overrun_events, overrun_frames)` for
    /// deferred logging off the real-time thread.
    pub fn take_overruns(&self) -> (u64, u64) {
        (
            self.overruns.swap(0, Ordering::AcqRel),
            self.overrun_frames.swap(0, Ordering::AcqRel),
        )
    }

    /// Consumer-side clear of all queued frames, metadata, and timestamp state.
    pub fn clear(&self) {
        let mw = self.meta_write.0.load(Ordering::Acquire);
        self.meta_read.0.store(mw, Ordering::Release);
        for fifo in &self.channels {
            fifo.clear();
        }
        self.rem_frames.store(0, Ordering::Relaxed);
        self.rem_mask.store(0, Ordering::Relaxed);
        self.rem_sample_rate.store(0, Ordering::Relaxed);
        self.rem_base_ts_ns.store(0, Ordering::Relaxed);
        self.rem_offset_frames.store(0, Ordering::Relaxed);
        self.last_emitted_ts_ns.store(0, Ordering::Relaxed);
        self.has_emitted.store(false, Ordering::Relaxed);
    }
}
