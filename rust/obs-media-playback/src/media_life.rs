//! The media's public lifecycle (`media-playback/media-life.h`, step 6b of
//! #7691): the options `mp_media_init()` normalises, the order in which it
//! sets the media up and starts its thread, the order in which
//! `mp_media_free()` stops the thread and releases the media, the requests
//! of `mp_media_play()`, `mp_media_play_pause()`, `mp_media_preload_frame()`,
//! `mp_media_stop()` and `mp_media_seek()`, and the getters
//! `mp_media_get_current_time()`, `mp_media_get_duration()` and
//! `mp_media_get_frames()`.
//!
//! All of them call the media only through [`LifeHost`]: pthread, `os_sem`,
//! `os_event`, the copies and frees, the FFmpeg frees, the requests to the
//! media thread (`mp_control_*()`), the log and the FFmpeg registration stay
//! in `media.c.h`, which implements it for the hybrid build through a C table
//! (see [`crate::ffi::media_life`]).

/// `struct mp_life_options`: what [`normalize`] reads of
/// `struct mp_media_info`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LifeOptions {
    pub is_local_file: bool,
    pub full_decode: bool,
    pub measure_duration: bool,
    pub speed: i32,
}

/// `struct mp_life_settings`: what the media keeps of them.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LifeSettings {
    /// In percent; 100 outside a local file or outside 1..=200.
    pub speed: i32,
    /// Only for a local file that is not decoded whole (the cache measures
    /// what it decodes).
    pub measure_duration: bool,
}

/// `MP_LIFE_NO_MUTEX` .. `MP_LIFE_NO_THREAD`: the step of [`init`] that
/// failed, as [`LifeHost::log_failed`] reports it.
pub const NO_MUTEX: i32 = 0;
pub const NO_SEMAPHORE: i32 = 1;
pub const NO_WAKE: i32 = 2;
pub const NO_THREAD: i32 = 3;

/// `MP_LIFE_PLAY` .. `MP_LIFE_KILL`: a request to the media thread.
pub const PLAY: i32 = 0;
pub const PLAY_PAUSE: i32 = 1;
pub const PRELOAD: i32 = 2;
pub const STOP: i32 = 3;
pub const SEEK: i32 = 4;
pub const KILL: i32 = 5;

/// `struct mp_life_command`: a request to the media thread, as
/// [`LifeHost::control`] makes it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LifeCommand {
    /// [`PLAY`] .. [`KILL`].
    pub kind: i32,
    /// [`PLAY`].
    pub looping: bool,
    pub reconnecting: bool,
    /// [`PLAY_PAUSE`].
    pub pause: bool,
    /// [`SEEK`], in milliseconds.
    pub pos: i64,
}

impl LifeCommand {
    /// A request with no arguments.
    #[must_use]
    pub const fn of(kind: i32) -> Self {
        Self {
            kind,
            looping: false,
            reconnecting: false,
            pause: false,
            pos: 0,
        }
    }
}

/// `struct mp_life_preload`: the three gates of [`preload_frame`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LifePreload {
    pub request_preload: bool,
    pub thread_valid: bool,
    pub has_preload_cb: bool,
}

/// `struct mp_life_position`: what [`current_time`] reads under the mutex.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LifePosition {
    pub base_pts: i64,
    pub speed: i32,
    pub start_time: i64,
}

/// `struct mp_life_facts`: what [`duration`] and [`frames`] read under the
/// mutex.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LifeFacts {
    /// The format context is published.
    pub has_fmt: bool,
    /// The header's video stream, < 0 without one.
    pub video_index: i32,
    pub nb_frames: i64,
    pub rate_num: i32,
    pub rate_den: i32,
    pub header_duration: i64,
    pub measured_duration: i64,
    pub measured_frames: i64,
}

/// The steps of the media the lifecycle calls (`struct mp_life_host`).
pub trait LifeHost {
    /// What [`init`] reads of `struct mp_media_info`.
    fn options(&mut self) -> LifeOptions;
    /// Clears the media, keeps the callbacks and the options of the info,
    /// `settings`, and initialises the packet pool.
    fn prepare(&mut self, settings: LifeSettings);
    /// `avdevice_register_all()` and `avformat_network_init()`, once.
    fn register_ffmpeg(&mut self);
    /// Sets the clock base of every media, once.
    fn start_clock(&mut self);
    /// `pthread_mutex_init()`; `false` when it failed.
    fn init_mutex(&mut self) -> bool;
    /// `os_sem_init()`; `false` when it failed.
    fn init_sem(&mut self) -> bool;
    /// `os_event_init()`; `false` when it failed.
    fn init_wake(&mut self) -> bool;
    /// The warning for [`NO_MUTEX`] .. [`NO_THREAD`].
    fn log_failed(&mut self, failure: i32);
    /// Copies the path and the format name and keeps the hardware decoding
    /// choice.
    fn copy_source(&mut self);
    /// `pthread_create()` of the media thread; `false` when it failed.
    fn create_thread(&mut self) -> bool;
    fn set_thread_valid(&mut self);

    fn lock(&mut self);
    fn unlock(&mut self);
    /// Wakes the media thread.
    fn wake(&mut self);
    /// The `mp_control_*()` of the request, with the mutex held.
    fn control(&mut self, command: LifeCommand);
    fn preload(&mut self) -> LifePreload;

    fn thread_valid(&mut self) -> bool;
    /// `pthread_join()` of the media thread.
    fn join(&mut self);
    /// `mp_decode_free()` of both decoders.
    fn free_decoders(&mut self);
    /// Frees the packets of the pool and the pool.
    fn free_packets(&mut self);
    /// `avformat_close_input()`.
    fn close_input(&mut self);
    fn destroy_mutex(&mut self);
    fn destroy_sem(&mut self);
    fn has_wake(&mut self) -> bool;
    fn destroy_wake(&mut self);
    /// Frees the scaler and its picture.
    fn free_scaler(&mut self);
    /// Frees the path, the format name and the FFmpeg options.
    fn free_strings(&mut self);
    /// Clears the media, as `mp_media_init()` found it.
    fn clear(&mut self);

    /// With the mutex held.
    fn position(&mut self) -> LifePosition;
    /// With the mutex held.
    fn facts(&mut self) -> LifeFacts;
    fn log_no_video(&mut self);
    fn log_estimate(&mut self);
}

/// `mp_life_normalize()`: `mp_media_init()`'s option rules. Stub (RED).
#[must_use]
pub const fn normalize(options: LifeOptions) -> LifeSettings {
    let _ = options;
    LifeSettings {
        speed: 0,
        measure_duration: false,
    }
}

/// `mp_life_init()` (`mp_media_init()`). Stub (RED).
pub fn init<H: LifeHost>(host: &mut H) -> bool {
    let _ = host;
    false
}

/// `mp_life_command()`. Stub (RED).
pub fn command<H: LifeHost>(host: &mut H, command: LifeCommand) {
    let _ = (host, command);
}

/// `mp_life_free()` (`mp_media_free()`). Stub (RED).
pub fn free<H: LifeHost>(host: &mut H) {
    let _ = host;
}

/// `mp_life_preload_frame()`. Stub (RED).
pub fn preload_frame<H: LifeHost>(host: &mut H) {
    let _ = host;
}

/// `mp_life_current_time()`. Stub (RED).
pub fn current_time<H: LifeHost>(host: &mut H) -> i64 {
    let _ = host;
    0
}

/// `mp_life_duration()`. Stub (RED).
pub fn duration<H: LifeHost>(host: &mut H) -> i64 {
    let _ = host;
    0
}

/// `mp_life_frames()`. Stub (RED).
pub fn frames<H: LifeHost>(host: &mut H) -> i64 {
    let _ = host;
    0
}
