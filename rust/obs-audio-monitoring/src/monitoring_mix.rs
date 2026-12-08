//! Low-latency monitoring mix engine backing `libobs/audio-monitoring/monitoring-mix`.

#![deny(unsafe_code)]

/// Default mix period in frames, matching upstream `kMonitoringMixPeriodFrames`.
pub const DEFAULT_MIX_PERIOD_FRAMES: usize = 256;

/// Maximum channels per mixed audio block (`MAX_AUDIO_CHANNELS`).
pub const MAX_AUDIO_CHANNELS: usize = 8;

/// Low-latency multi-source monitoring mixer.
pub struct MonitoringMixEngine {
    _private: (),
}

/// Timing metadata for a video-synced source audio packet.
#[derive(Debug, Clone, Copy, Default)]
pub struct SourceAudioTiming {
    pub timestamp: u64,
    pub now_ns: u64,
    pub last_frame_ts: u64,
    pub sync_offset: i64,
    pub decouple_audio: bool,
}

impl MonitoringMixEngine {
    /// Creates a new monitoring mix engine.
    pub fn new(_sample_rate: u32, _channels: usize, _block_size: usize) -> Option<Self> {
        todo!("implement MonitoringMixEngine::new")
    }

    /// Registers a monitored source and returns its non-zero handle ID.
    pub fn add_source(&mut self, _source_has_video: bool) -> u64 {
        todo!("implement MonitoringMixEngine::add_source")
    }

    /// Unregisters a monitored source by ID.
    pub fn remove_source(&mut self, _source_id: u64) -> bool {
        todo!("implement MonitoringMixEngine::remove_source")
    }

    /// Pushes planar audio frames for `source_id`.
    pub fn push_audio(&mut self, _source_id: u64, _planes: &[&[f32]], _timing: SourceAudioTiming) {
        todo!("implement MonitoringMixEngine::push_audio")
    }

    /// Mixes up to `block_size` frames from `sources` (`(id, user_volume)`) into
    /// `out_planes`, clamping NaNs to `0.0` and out-of-range samples to `[-1.0, 1.0]`.
    pub fn mix_block(&mut self, _sources: &[(u64, f32)], _out_planes: &mut [&mut [f32]]) -> usize {
        todo!("implement MonitoringMixEngine::mix_block")
    }
}
