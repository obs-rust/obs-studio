//! Safe core of `libobs/obs-source-init.c.h`: `obs_source_init()`, the
//! internal initialization `obs_source_create_internal()` runs on a new
//! source after its context and defaults, with its
//! `allocate_audio_output_buffer()` and `allocate_audio_mix_buffer()`
//! steps. All three are static; the C reaches the port through the hidden
//! wrapper `obs_source_create_internal_init()`.
//!
//! [`init`], in the C's order:
//!
//! - `user_volume` and `volume` 1.0, `sync_offset` 0, `balance` 0.5 and
//!   `audio_active` true;
//! - eight mutexes set to their init value (every one but
//!   `audio_actions_mutex`), then all nine initialized: `filter_mutex`
//!   recursive, `audio_buf_mutex`, `audio_actions_mutex`, `audio_cb_mutex`,
//!   `audio_mutex`, `async_mutex` recursive, `caption_cb_mutex`,
//!   `media_actions_mutex` and `settings_mutex`; the first that fails ends the init with false
//!   and nothing after it run;
//! - an audio source (`OBS_SOURCE_AUDIO`) or, when it is not one, a
//!   composite source (`OBS_SOURCE_COMPOSITE`), the flags read again for the
//!   second test as the C reads them: one zeroed allocation of
//!   `AUDIO_OUTPUT_FRAMES * MAX_AUDIO_CHANNELS * MAX_AUDIO_MIXES` floats,
//!   `audio_output_buf[mix][ch]` at
//!   `mix * FRAMES * CHANNELS + FRAMES * ch`;
//! - `info.audio_mix` set: one zeroed allocation of
//!   `AUDIO_OUTPUT_FRAMES * MAX_AUDIO_CHANNELS` floats, `audio_mix_buf[ch]`
//!   at `FRAMES * ch`;
//! - a transition (`info.type == OBS_SOURCE_TYPE_TRANSITION`):
//!   `obs_transition_init()`, whose failure ends the init with false;
//! - `obs_context_init_control()` with `obs_source_destroy` as the destroy
//!   callback, then `deinterlace_top_first` true, `audio_mixers` 0xFF and a
//!   new `private_settings`; true.
//!
//! The field stores and reads, the mutexes, the allocations and the calls
//! stay C, reached through [`SourceInit`] one access at a time. The
//! buffers' layout is the core's: the host is told each pointer as an
//! offset in floats into the allocation it returned.
//!
//! No intentional differences from C.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

/// `OBS_SOURCE_AUDIO`.
pub const OBS_SOURCE_AUDIO: u32 = 1 << 1;
/// `OBS_SOURCE_COMPOSITE`.
pub const OBS_SOURCE_COMPOSITE: u32 = 1 << 6;
/// `OBS_SOURCE_TYPE_TRANSITION`.
pub const OBS_SOURCE_TYPE_TRANSITION: i32 = 2;
/// `AUDIO_OUTPUT_FRAMES` (`media-io/audio-io.h`).
pub const AUDIO_OUTPUT_FRAMES: usize = 1024;
/// `MAX_AUDIO_CHANNELS` (`media-io/audio-io.h`).
pub const MAX_AUDIO_CHANNELS: usize = 8;
/// `MAX_AUDIO_MIXES` (`media-io/audio-io.h`).
pub const MAX_AUDIO_MIXES: usize = 6;
/// `sizeof(float)`.
pub const FLOAT_SIZE: usize = 4;
/// The floats of one mix: every channel's frames in a row.
pub const MIX_FLOATS: usize = AUDIO_OUTPUT_FRAMES * MAX_AUDIO_CHANNELS;
/// The bytes `allocate_audio_output_buffer()` allocates.
pub const OUTPUT_BUFFER_SIZE: usize = FLOAT_SIZE * MIX_FLOATS * MAX_AUDIO_MIXES;
/// The bytes `allocate_audio_mix_buffer()` allocates.
pub const MIX_BUFFER_SIZE: usize = FLOAT_SIZE * MIX_FLOATS;
/// `audio_mixers`' first value: every mix.
pub const ALL_MIXERS: u32 = 0xFF;

/// The source's mutexes `obs_source_init()` sets up. The values cross the
/// C ABI (`enum obs_source_init_mutex` of `obs-source-init-fields.c.h`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum Mutex {
    /// `filter_mutex`.
    Filter = 0,
    /// `async_mutex`.
    Async = 1,
    /// `audio_mutex`.
    Audio = 2,
    /// `audio_buf_mutex`.
    AudioBuf = 3,
    /// `audio_actions_mutex`.
    AudioActions = 4,
    /// `audio_cb_mutex`.
    AudioCb = 5,
    /// `caption_cb_mutex`.
    CaptionCb = 6,
    /// `media_actions_mutex`.
    MediaActions = 7,
    /// `settings_mutex`.
    Settings = 8,
}

impl Mutex {
    /// The value that crosses the C ABI.
    pub const fn value(self) -> i32 {
        match self {
            Self::Filter => 0,
            Self::Async => 1,
            Self::Audio => 2,
            Self::AudioBuf => 3,
            Self::AudioActions => 4,
            Self::AudioCb => 5,
            Self::CaptionCb => 6,
            Self::MediaActions => 7,
            Self::Settings => 8,
        }
    }
}

/// What `obs_source_init(source)` does to the source, in the order it does
/// it. The source is the host's.
pub trait SourceInit {
    /// A zeroed allocation, as the host returned it.
    type Buffer: Copy;
    /// `source->user_volume = volume`.
    fn set_user_volume(&mut self, volume: f32);
    /// `source->volume = volume`.
    fn set_volume(&mut self, volume: f32);
    /// `source->sync_offset = offset`.
    fn set_sync_offset(&mut self, offset: i64);
    /// `source->balance = balance`.
    fn set_balance(&mut self, balance: f32);
    /// `source->audio_active = active`.
    fn set_audio_active(&mut self, active: bool);
    /// `pthread_mutex_init_value(&source-><mutex>)`.
    fn mutex_init_value(&mut self, mutex: Mutex);
    /// `pthread_mutex_init(&source-><mutex>, NULL) == 0`.
    fn mutex_init(&mut self, mutex: Mutex) -> bool;
    /// `pthread_mutex_init_recursive(&source-><mutex>) == 0`.
    fn mutex_init_recursive(&mut self, mutex: Mutex) -> bool;
    /// `source->info.output_flags`, read now.
    fn output_flags(&mut self) -> u32;
    /// `source->info.audio_mix != NULL`, read now.
    fn has_audio_mix(&mut self) -> bool;
    /// `source->info.type`, read now.
    fn source_type(&mut self) -> i32;
    /// `bzalloc(size)`.
    fn alloc_zeroed(&mut self, size: usize) -> Self::Buffer;
    /// `source->audio_output_buf[mix][ch] = (float *)buffer + offset`.
    fn set_output_buf(&mut self, mix: usize, ch: usize, buffer: Self::Buffer, offset: usize);
    /// `source->audio_mix_buf[ch] = (float *)buffer + offset`.
    fn set_mix_buf(&mut self, ch: usize, buffer: Self::Buffer, offset: usize);
    /// `obs_transition_init(source)`.
    fn transition_init(&mut self) -> bool;
    /// `obs_context_init_control(&source->context, source,
    /// (obs_destroy_cb)obs_source_destroy)`.
    fn init_control(&mut self);
    /// `source->deinterlace_top_first = top_first`.
    fn set_deinterlace_top_first(&mut self, top_first: bool);
    /// `source->audio_mixers = mixers`.
    fn set_audio_mixers(&mut self, mixers: u32);
    /// `source->private_settings = obs_data_create()`.
    fn create_private_settings(&mut self);
}

/// The mutexes set to their init value first, in the C's order (not
/// `audio_actions_mutex`).
const INIT_VALUES: [Mutex; 8] = [
    Mutex::Filter,
    Mutex::Async,
    Mutex::Audio,
    Mutex::AudioBuf,
    Mutex::AudioCb,
    Mutex::CaptionCb,
    Mutex::MediaActions,
    Mutex::Settings,
];

/// The inits in the C's order, true for a recursive one.
const INITS: [(Mutex, bool); 9] = [
    (Mutex::Filter, true),
    (Mutex::AudioBuf, false),
    (Mutex::AudioActions, false),
    (Mutex::AudioCb, false),
    (Mutex::Audio, false),
    (Mutex::Async, true),
    (Mutex::CaptionCb, false),
    (Mutex::MediaActions, false),
    (Mutex::Settings, false),
];

/// `allocate_audio_output_buffer()`.
fn allocate_audio_output_buffer<H: SourceInit>(host: &mut H) {
    let buffer = host.alloc_zeroed(OUTPUT_BUFFER_SIZE);
    let mut mix_pos = 0;
    for mix in 0..MAX_AUDIO_MIXES {
        let mut offset = mix_pos;
        for ch in 0..MAX_AUDIO_CHANNELS {
            host.set_output_buf(mix, ch, buffer, offset);
            offset = offset.saturating_add(AUDIO_OUTPUT_FRAMES);
        }
        mix_pos = mix_pos.saturating_add(MIX_FLOATS);
    }
}

/// `allocate_audio_mix_buffer()`.
fn allocate_audio_mix_buffer<H: SourceInit>(host: &mut H) {
    let buffer = host.alloc_zeroed(MIX_BUFFER_SIZE);
    let mut offset = 0;
    for ch in 0..MAX_AUDIO_CHANNELS {
        host.set_mix_buf(ch, buffer, offset);
        offset = offset.saturating_add(AUDIO_OUTPUT_FRAMES);
    }
}

/// `obs_source_init(source)`.
pub fn init<H: SourceInit>(host: &mut H) -> bool {
    host.set_user_volume(1.0);
    host.set_volume(1.0);
    host.set_sync_offset(0);
    host.set_balance(0.5);
    host.set_audio_active(true);
    for mutex in INIT_VALUES {
        host.mutex_init_value(mutex);
    }

    for (mutex, recursive) in INITS {
        let ok = if recursive {
            host.mutex_init_recursive(mutex)
        } else {
            host.mutex_init(mutex)
        };
        if !ok {
            return false;
        }
    }

    // is_audio_source() || is_composite_source(): the flags read again.
    if host.output_flags() & OBS_SOURCE_AUDIO != 0
        || host.output_flags() & OBS_SOURCE_COMPOSITE != 0
    {
        allocate_audio_output_buffer(host);
    }
    if host.has_audio_mix() {
        allocate_audio_mix_buffer(host);
    }

    if host.source_type() == OBS_SOURCE_TYPE_TRANSITION && !host.transition_init() {
        return false;
    }

    host.init_control();

    host.set_deinterlace_top_first(true);
    host.set_audio_mixers(ALL_MIXERS);

    host.create_private_settings();
    true
}
