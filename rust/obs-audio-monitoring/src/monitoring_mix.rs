//! Low-latency monitoring mix engine backing `libobs/audio-monitoring/monitoring-mix`.
//!
//! Improvements over upstream `libobs/audio-monitoring/monitoring-mix.c`:
//! - Per-channel cache-line-padded power-of-two [`SpscFifo`] rings (16384 frames).
//! - Producer (`push_audio` on a [`MonitoringMixSource`]) and consumer
//!   (`mix_sources` on the mix thread) operate lock-free across the audio ring.
//! - Reuses `crate::monitor_delay` for video-sync delay compensation with a
//!   pre-allocated reusable packet buffer (avoiding repeated allocations).
//! - Active-channel-only zeroing and direct ring-to-mix accumulation without
//!   an intermediate per-source stack buffer, followed by branchless clamping.

#![deny(unsafe_code)]

use core::sync::atomic::{AtomicU32, Ordering};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use crate::contiguous_ring::{ContiguousSpscFifo, RingBacking};
use crate::monitor_delay::{self, Verdict};

/// Minimum supported clock-driven monitoring mix period in frames.
pub const MIN_MIX_PERIOD_FRAMES: usize = 16;

/// Maximum supported clock-driven monitoring mix period in frames.
pub const MAX_MIX_PERIOD_FRAMES: usize = 1024;

/// Default mix period in frames, matching upstream `kMonitoringMixPeriodFrames`.
pub const DEFAULT_MIX_PERIOD_FRAMES: usize = 256;

/// Returns whether `frames` is a valid power-of-two clock-driven mix period.
#[must_use]
pub const fn is_valid_mix_period(frames: usize) -> bool {
    frames >= MIN_MIX_PERIOD_FRAMES && frames <= MAX_MIX_PERIOD_FRAMES && frames.is_power_of_two()
}

/// Per-channel FIFO capacity (power-of-two >= upstream's 16384 usable frames).
pub const MONITORING_FIFO_CAPACITY: usize = 16_384;

/// Maximum channels per mixed audio block (`MAX_AUDIO_CHANNELS`).
pub const MAX_AUDIO_CHANNELS: usize = 8;

/// Timing metadata for a video-synced source audio packet.
#[derive(Debug, Clone, Copy, Default)]
pub struct SourceAudioTiming {
    pub timestamp: u64,
    pub now_ns: u64,
    pub last_frame_ts: u64,
    pub sync_offset: i64,
    pub decouple_audio: bool,
}

struct DelayPacket {
    timestamp: u64,
    frames: usize,
    /// Planar channel data (`channels * frames` floats).
    samples: Vec<f32>,
}

struct DelayState {
    last_recv_time: u64,
    prev_video_ts: u64,
    time_since_prev: u64,
    queue: VecDeque<DelayPacket>,
    /// Pool of recycled `Vec<f32>` buffers to avoid steady-state heap allocations.
    recycle: Vec<Vec<f32>>,
}

impl DelayState {
    fn new() -> Self {
        Self {
            last_recv_time: 0,
            prev_video_ts: 0,
            time_since_prev: 0,
            queue: VecDeque::with_capacity(16),
            recycle: Vec::with_capacity(16),
        }
    }

    fn take_buf(&mut self, len: usize) -> Vec<f32> {
        let mut buf = self.recycle.pop().unwrap_or_default();
        buf.clear();
        buf.reserve(len);
        buf
    }

    fn return_buf(&mut self, mut buf: Vec<f32>) {
        if self.recycle.len() < 32 {
            buf.clear();
            self.recycle.push(buf);
        }
    }

    fn clear_queue(&mut self) {
        while let Some(pkt) = self.queue.pop_front() {
            self.return_buf(pkt.samples);
        }
    }
}

/// One monitored source attached to the monitoring mix.
///
/// The producer thread calls [`MonitoringMixSource::push_audio`] and the mix
/// thread calls [`MonitoringMixSource::mix_into`] concurrently with zero
/// contention on the sample rings.
pub struct MonitoringMixSource {
    sample_rate: u32,
    channels: usize,
    source_has_video: bool,
    fifos: Vec<ContiguousSpscFifo>,
    /// Producer-only delay state; never touched by the mix consumer thread.
    delay: Mutex<DelayState>,
}

impl MonitoringMixSource {
    /// Creates a new monitored source with `channels` contiguous SPSC FIFOs.
    #[must_use]
    pub fn new(sample_rate: u32, channels: usize, source_has_video: bool) -> Option<Self> {
        if sample_rate == 0 || channels == 0 || channels > MAX_AUDIO_CHANNELS {
            return None;
        }
        let mut fifos = Vec::with_capacity(channels);
        for _ in 0..channels {
            fifos.push(ContiguousSpscFifo::new(MONITORING_FIFO_CAPACITY)?);
        }
        Self::from_fifos(sample_rate, fifos, source_has_video)
    }

    /// Creates a monitored source from pre-constructed per-channel SPSC FIFOs.
    #[must_use]
    pub fn from_fifos(
        sample_rate: u32,
        fifos: Vec<ContiguousSpscFifo>,
        source_has_video: bool,
    ) -> Option<Self> {
        let channels = fifos.len();
        if sample_rate == 0 || channels == 0 || channels > MAX_AUDIO_CHANNELS {
            return None;
        }
        Some(Self {
            sample_rate,
            channels,
            source_has_video,
            fifos,
            delay: Mutex::new(DelayState::new()),
        })
    }

    /// Returns the readable frame count for `channel`, or `0` if out of range.
    #[must_use]
    pub fn channel_readable_frames(&self, channel: usize) -> usize {
        self.fifos
            .get(channel)
            .map_or(0, ContiguousSpscFifo::readable_frames)
    }

    /// Returns the ring-buffer backing strategy used by this source's channels.
    #[must_use]
    pub fn ring_backing(&self) -> RingBacking {
        self.fifos
            .first()
            .map_or(RingBacking::BipBuffer, ContiguousSpscFifo::backing)
    }

    /// Pushes planar audio frames into this source's monitoring FIFOs.
    pub fn push_audio(&self, planes: &[&[f32]], timing: SourceAudioTiming) {
        if planes.len() < self.channels {
            return;
        }
        let frames = planes[0].len();
        if frames == 0 {
            return;
        }

        if self.source_has_video && !timing.decouple_audio {
            self.push_with_video_delay(planes, frames, timing);
            return;
        }

        self.write_planes_to_fifos(planes, frames);
    }

    fn write_planes_to_fifos(&self, planes: &[&[f32]], frames: usize) {
        let min_plane_len = planes
            .iter()
            .take(self.channels)
            .map(|p| p.len())
            .min()
            .unwrap_or(0);
        let writable = self
            .fifos
            .iter()
            .take(self.channels)
            .map(ContiguousSpscFifo::writable_frames)
            .min()
            .unwrap_or(0);
        let to_write = frames.min(min_plane_len).min(writable);
        if to_write == 0 {
            return;
        }
        // Write channel `channels - 1` down to `0` so channel 0 acts as the
        // publication barrier for readable frame counts on the consumer side.
        // Because `to_write` is bounded by the minimum writable space and plane
        // length across all channels, every channel advances identically (#8115).
        for ch in (0..self.channels).rev() {
            let slice = &planes[ch][..to_write];
            let _ = self.fifos[ch].write(slice);
        }
    }

    fn push_with_video_delay(&self, planes: &[&[f32]], frames: usize, timing: SourceAudioTiming) {
        let Ok(mut state) = self.delay.lock() else {
            return;
        };

        if monitor_delay::stale(&mut state.last_recv_time, timing.now_ns) {
            state.clear_queue();
        }

        let adjusted_ts = timing
            .timestamp
            .wrapping_add(timing.sync_offset.cast_unsigned());
        let total = frames.saturating_mul(self.channels);
        let mut samples = state.take_buf(total);
        for plane in planes.iter().take(self.channels) {
            let n = frames.min(plane.len());
            samples.extend_from_slice(&plane[..n]);
            if n < frames {
                samples.resize(samples.len() + (frames - n), 0.0);
            }
        }
        state.queue.push_back(DelayPacket {
            timestamp: adjusted_ts,
            frames,
            samples,
        });

        let packet_ns = audio_frames_to_ns(self.sample_rate, frames as u64);
        let state = &mut *state;
        monitor_delay::track_video_ts(
            &mut state.prev_video_ts,
            &mut state.time_since_prev,
            timing.last_frame_ts,
            packet_ns,
        );

        let padding_frames = self
            .fifos
            .iter()
            .take(self.channels)
            .map(ContiguousSpscFifo::readable_frames)
            .min()
            .unwrap_or(0) as u64;
        let padding_ns = audio_frames_to_ns(self.sample_rate, padding_frames);

        while let Some(front) = state.queue.front() {
            let f = monitor_delay::diff(front.timestamp, padding_ns, timing.last_frame_ts);
            let bad_diff = monitor_delay::unsynced(timing.last_frame_ts, f.diff)
                || monitor_delay::stalled(state.time_since_prev);

            match monitor_delay::judge(bad_diff, f.diff) {
                Verdict::Hold => return,
                Verdict::Drag if state.queue.len() > 1 => {
                    if let Some(dropped) = state.queue.pop_front() {
                        state.return_buf(dropped.samples);
                    }
                    continue;
                }
                Verdict::Drag | Verdict::Play => {
                    if let Some(pkt) = state.queue.pop_front() {
                        self.write_flat_packet_to_fifos(&pkt.samples, pkt.frames);
                        state.return_buf(pkt.samples);
                    }
                    return;
                }
            }
        }
    }

    fn write_flat_packet_to_fifos(&self, samples: &[f32], frames: usize) {
        if frames == 0 {
            return;
        }
        let max_packet_frames = (0..self.channels)
            .map(|ch| samples.len().saturating_sub(ch.saturating_mul(frames)))
            .min()
            .unwrap_or(0);
        let writable = self
            .fifos
            .iter()
            .take(self.channels)
            .map(ContiguousSpscFifo::writable_frames)
            .min()
            .unwrap_or(0);
        let to_write = frames.min(max_packet_frames).min(writable);
        if to_write == 0 {
            return;
        }
        for ch in (0..self.channels).rev() {
            let start = ch * frames;
            let end = start + to_write;
            let _ = self.fifos[ch].write(&samples[start..end]);
        }
    }

    /// Mixes up to `max_frames` from this source into `mix_planes` scaled by
    /// `volume`. Returns the number of frames mixed.
    pub fn mix_into(&self, max_frames: usize, volume: f32, mix_planes: &mut [&mut [f32]]) -> usize {
        if mix_planes.len() < self.channels || max_frames == 0 {
            return 0;
        }
        let readable = self
            .fifos
            .iter()
            .take(self.channels)
            .map(ContiguousSpscFifo::readable_frames)
            .min()
            .unwrap_or(0);
        if readable == 0 {
            return 0;
        }
        let min_dst_len = mix_planes
            .iter()
            .take(self.channels)
            .map(|p| p.len())
            .min()
            .unwrap_or(0);
        let frames = readable.min(max_frames).min(min_dst_len);
        if frames == 0 {
            return 0;
        }
        for ch in (0..self.channels).rev() {
            let dst = &mut mix_planes[ch][..frames];
            let mut offset = 0usize;
            while offset < frames {
                let remaining = frames - offset;
                let got = self.fifos[ch].read_contiguous(remaining, |src| {
                    for (out, &sample) in dst[offset..offset + src.len()].iter_mut().zip(src.iter())
                    {
                        *out += sample * volume;
                    }
                });
                if got == 0 {
                    return 0;
                }
                offset += got;
            }
        }
        frames
    }
}

/// Multi-source low-latency monitoring mix engine.
pub struct MonitoringMixEngine {
    sample_rate: u32,
    channels: usize,
    block_size: usize,
    next_id: u64,
    sources: Vec<(u64, Arc<MonitoringMixSource>)>,
}

impl MonitoringMixEngine {
    /// Creates a new monitoring mix engine.
    #[must_use]
    pub fn new(sample_rate: u32, channels: usize, block_size: usize) -> Option<Self> {
        if sample_rate == 0 || channels == 0 || channels > MAX_AUDIO_CHANNELS || block_size == 0 {
            return None;
        }
        Some(Self {
            sample_rate,
            channels,
            block_size,
            next_id: 1,
            sources: Vec::new(),
        })
    }

    /// Configured sample rate in Hz.
    #[must_use]
    pub const fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Configured channel count.
    #[must_use]
    pub const fn channels(&self) -> usize {
        self.channels
    }

    /// Configured block period in frames.
    #[must_use]
    pub const fn block_size(&self) -> usize {
        self.block_size
    }

    /// Updates the clock-driven block period in frames (power-of-two in `[16, 1024]`).
    pub fn set_block_size(&mut self, block_size: usize) -> bool {
        if !is_valid_mix_period(block_size) {
            return false;
        }
        self.block_size = block_size;
        true
    }

    /// Clock-driven pull of up to `requested_frames` (supporting sub-256-frame
    /// 32/64/128-frame device clocks) with zero allocations.
    pub fn pull_frames(
        &mut self,
        requested_frames: usize,
        sources: &[(u64, f32)],
        out_planes: &mut [&mut [f32]],
    ) -> usize {
        if out_planes.len() < self.channels || requested_frames == 0 {
            return 0;
        }
        let max_frames = out_planes
            .iter()
            .take(self.channels)
            .map(|p| p.len())
            .min()
            .unwrap_or(0)
            .min(requested_frames)
            .min(MAX_MIX_PERIOD_FRAMES);
        if max_frames == 0 {
            return 0;
        }

        for plane in out_planes.iter_mut().take(self.channels) {
            plane[..max_frames].fill(0.0);
        }

        let mut mixed_frames = 0;
        for &(id, volume) in sources {
            if let Some((_, src)) = self.sources.iter().find(|(sid, _)| *sid == id) {
                let frames = src.mix_into(max_frames, volume, out_planes);
                if frames > mixed_frames {
                    mixed_frames = frames;
                }
            }
        }

        if mixed_frames > 0 {
            clamp_planes(out_planes, self.channels, mixed_frames);
        }
        mixed_frames
    }

    /// Registers a monitored source and returns its non-zero handle ID.
    pub fn add_source(&mut self, source_has_video: bool) -> u64 {
        let Some(src) = MonitoringMixSource::new(self.sample_rate, self.channels, source_has_video)
        else {
            return 0;
        };
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.sources.push((id, Arc::new(src)));
        id
    }

    /// Unregisters a monitored source by ID.
    pub fn remove_source(&mut self, source_id: u64) -> bool {
        if let Some(pos) = self.sources.iter().position(|(id, _)| *id == source_id) {
            self.sources.swap_remove(pos);
            true
        } else {
            false
        }
    }

    /// Pushes planar audio frames for `source_id`.
    pub fn push_audio(&mut self, source_id: u64, planes: &[&[f32]], timing: SourceAudioTiming) {
        if let Some((_, src)) = self.sources.iter().find(|(id, _)| *id == source_id) {
            src.push_audio(planes, timing);
        }
    }

    /// Mixes up to `block_size` frames from `sources` (`(id, user_volume)`) into
    /// `out_planes`, clamping NaNs to `0.0` and out-of-range samples to `[-1.0, 1.0]`.
    pub fn mix_block(&mut self, sources: &[(u64, f32)], out_planes: &mut [&mut [f32]]) -> usize {
        if out_planes.len() < self.channels {
            return 0;
        }
        let max_frames = out_planes
            .iter()
            .take(self.channels)
            .map(|p| p.len())
            .min()
            .unwrap_or(0)
            .min(self.block_size);
        if max_frames == 0 {
            return 0;
        }

        // Zero only the active channels and active frame range.
        for plane in out_planes.iter_mut().take(self.channels) {
            plane[..max_frames].fill(0.0);
        }

        let mut mixed_frames = 0;
        for &(id, volume) in sources {
            if let Some((_, src)) = self.sources.iter().find(|(sid, _)| *sid == id) {
                let frames = src.mix_into(max_frames, volume, out_planes);
                if frames > mixed_frames {
                    mixed_frames = frames;
                }
            }
        }

        if mixed_frames > 0 {
            clamp_planes(out_planes, self.channels, mixed_frames);
        }
        mixed_frames
    }
}

/// Clamps `planes[0..channels][0..frames]` to `[-1.0, 1.0]`, replacing NaNs with `0.0`.
pub fn clamp_planes(planes: &mut [&mut [f32]], channels: usize, frames: usize) {
    for plane in planes.iter_mut().take(channels) {
        for sample in plane.iter_mut().take(frames) {
            let s = *sample;
            *sample = if s.is_nan() { 0.0 } else { s.clamp(-1.0, 1.0) };
        }
    }
}

/// Active clock source driving [`MonitoringMixEngine`] dispatch (#6434).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockSourceMode {
    /// Fallback software timer loop (`mmix_sources_thread`).
    Timer,
    /// Active hardware audio callback driving `monitoring_mix_pull()`.
    HardwarePull,
}

/// Lock-free coordinator switching monitoring-mix dispatch between the
/// fallback software timer and hardware-clock pull callbacks (#6434).
pub struct HardwareClockCoordinator {
    active_hw_clocks: AtomicU32,
    period_frames: AtomicU32,
    default_period: u32,
}

impl HardwareClockCoordinator {
    /// Creates a coordinator starting in [`ClockSourceMode::Timer`] mode.
    #[must_use]
    pub fn new(default_period: u32) -> Self {
        let clamped = if is_valid_mix_period(default_period as usize) {
            default_period
        } else {
            DEFAULT_MIX_PERIOD_FRAMES as u32
        };
        Self {
            active_hw_clocks: AtomicU32::new(0),
            period_frames: AtomicU32::new(clamped),
            default_period: clamped,
        }
    }

    /// Registers an active hardware clock at `period_frames`. Returns `false`
    /// if `period_frames` is not a valid monitoring-mix quantum.
    pub fn acquire(&self, period_frames: u32) -> bool {
        if !is_valid_mix_period(period_frames as usize) {
            return false;
        }
        let prev = self.active_hw_clocks.fetch_add(1, Ordering::AcqRel);
        if prev == 0 {
            self.period_frames.store(period_frames, Ordering::Release);
        } else {
            let mut cur = self.period_frames.load(Ordering::Acquire);
            while period_frames < cur {
                match self.period_frames.compare_exchange_weak(
                    cur,
                    period_frames,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                ) {
                    Ok(_) => break,
                    Err(actual) => cur = actual,
                }
            }
        }
        true
    }

    /// Unregisters one hardware clock; resumes timer dispatch when the last
    /// hardware clock releases.
    pub fn release(&self) {
        let mut cur = self.active_hw_clocks.load(Ordering::Acquire);
        while cur > 0 {
            match self.active_hw_clocks.compare_exchange_weak(
                cur,
                cur - 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    if cur == 1 {
                        self.period_frames
                            .store(self.default_period, Ordering::Release);
                    }
                    return;
                }
                Err(actual) => cur = actual,
            }
        }
    }

    /// Current clock mode.
    #[must_use]
    pub fn mode(&self) -> ClockSourceMode {
        if self.active_hw_clocks.load(Ordering::Acquire) > 0 {
            ClockSourceMode::HardwarePull
        } else {
            ClockSourceMode::Timer
        }
    }

    /// Whether the software timer loop should mix and dispatch this tick.
    #[must_use]
    pub fn should_timer_dispatch(&self) -> bool {
        self.active_hw_clocks.load(Ordering::Acquire) == 0
    }

    /// Currently negotiated period in frames.
    #[must_use]
    pub fn period_frames(&self) -> u32 {
        self.period_frames.load(Ordering::Acquire)
    }

    /// Replaces the negotiated period without changing the hardware-clock
    /// count. Returns `false` if `period_frames` is not a valid monitoring-mix
    /// quantum, as the C's `obs_monitoring_mix_period_set()` does.
    pub fn set_period_frames(&self, period_frames: u32) -> bool {
        if !is_valid_mix_period(period_frames as usize) {
            return false;
        }
        self.period_frames.store(period_frames, Ordering::Release);
        true
    }

    /// Number of active registered hardware clocks.
    #[must_use]
    pub fn active_hw_clocks(&self) -> u32 {
        self.active_hw_clocks.load(Ordering::Acquire)
    }
}

/// Converts audio frame count to nanoseconds (`frames * 1e9 / sample_rate`).
#[must_use]
pub const fn audio_frames_to_ns(sample_rate: u32, frames: u64) -> u64 {
    if sample_rate == 0 {
        return 0;
    }
    ((frames as u128 * 1_000_000_000u128) / (sample_rate as u128)) as u64
}
