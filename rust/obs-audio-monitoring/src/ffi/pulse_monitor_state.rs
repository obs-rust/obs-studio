//! `struct audio_monitor` and the file statics of the PulseAudio output
//! monitor (`pulseaudio-output-monitor.h`, `pulseaudio-output-adapter.c.h`),
//! owned by Rust (#7711). C only ever holds the pointer.
//!
//! Several threads reach one monitor, so it is split by who may touch what:
//!
//! - [`Config`] is written while nobody else can reach the monitor: before it
//!   is registered, and by a reset, which holds `monitoring_mutex` and has
//!   removed the capture callback. Everyone else reads it.
//! - The opening number is read and written under `monitoring_mutex`, also
//!   while the capture callback runs, so it is an atomic of its own.
//! - [`Playback`] belongs to the holder of the playback lock, or to a thread
//!   that has removed the capture callback.

#![cfg(all(
    feature = "pulseaudio",
    any(target_os = "linux", target_os = "freebsd")
))]

use std::cell::UnsafeCell;
use std::collections::VecDeque;
use std::ffi::{CString, c_void};
use std::ptr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, AtomicU64};

use super::libpulse::{pa_buffer_attr, pa_sample_spec};
use super::pulse_stream::Stream;
use crate::pulse_output::{MAX_AV_PLANES, SERVER_LOST_FIRST_DELAY_MS};
use crate::pulse_stream_flags::Backlog;

/// A `pthread_mutex_t` that is locked and unlocked in separate steps, as the
/// core asks for it. It must not move once it was locked.
pub struct RawLock(UnsafeCell<libc::pthread_mutex_t>);

// SAFETY: a pthread mutex is made to be used from several threads.
unsafe impl Send for RawLock {}
// SAFETY: as above.
unsafe impl Sync for RawLock {}

impl RawLock {
    pub const fn new() -> Self {
        Self(UnsafeCell::new(libc::PTHREAD_MUTEX_INITIALIZER))
    }

    pub(super) fn lock(&self) {
        // SAFETY: a statically initialized mutex.
        unsafe { libc::pthread_mutex_lock(self.0.get()) };
    }

    pub(super) fn try_lock(&self) -> bool {
        // SAFETY: a statically initialized mutex.
        unsafe { libc::pthread_mutex_trylock(self.0.get()) == 0 }
    }

    pub(super) fn unlock(&self) {
        // SAFETY: the core pairs this with `lock` or `try_lock` on this thread.
        unsafe { libc::pthread_mutex_unlock(self.0.get()) };
    }
}

impl Default for RawLock {
    fn default() -> Self {
        Self::new()
    }
}

/// `sink_event_mutex` and what it guards. The atomics carry no order of their
/// own: the mutex does, except for the delay, which only the queue's thread
/// uses while the queue runs.
pub struct SinkEvents {
    pub(super) lock: RawLock,
    /// `os_task_queue_t *sink_event_queue`.
    pub(super) queue: AtomicPtr<c_void>,
    pub(super) server_lost_queued: AtomicBool,
    pub(super) server_lost_delay_ms: AtomicU32,
    pub(super) stream_lost_retry_ns: AtomicU64,
    /// The monitors `audio_monitor_reset()` noted for
    /// `audio_monitor_reset_finish()` (#7981).
    pub(super) resets: Mutex<Vec<NotedReset>>,
    /// The queues being destroyed, by address: their tasks give up waiting
    /// for the server (#7981).
    pub(super) retiring: Mutex<Vec<usize>>,
}

/// One noted reset: the monitor, its opening and a source reference.
pub(super) struct NotedReset {
    pub(super) monitor: *mut c_void,
    pub(super) opening: u64,
    pub(super) source: *mut c_void,
}

// SAFETY: two addresses libobs owns, handed from the thread that noted them to
// the one that finishes the reset; the reference keeps the source alive, and
// the monitor is only used once it is found on the list again.
unsafe impl Send for NotedReset {}

impl SinkEvents {
    pub const fn new() -> Self {
        Self {
            lock: RawLock::new(),
            queue: AtomicPtr::new(ptr::null_mut()),
            server_lost_queued: AtomicBool::new(false),
            server_lost_delay_ms: AtomicU32::new(SERVER_LOST_FIRST_DELAY_MS),
            stream_lost_retry_ns: AtomicU64::new(0),
            resets: Mutex::new(Vec::new()),
            retiring: Mutex::new(Vec::new()),
        }
    }
}

impl Default for SinkEvents {
    fn default() -> Self {
        Self::new()
    }
}

/// How the monitor plays: set when it opens, and read from then on.
pub(super) struct Config {
    /// `obs_source_t *`; the source owns the monitor.
    pub(super) source: *mut c_void,
    pub(super) stream: Option<Stream>,
    pub(super) device: Option<CString>,
    pub(super) speakers: u32,
    pub(super) format: i32,
    pub(super) samples_per_sec: u32,
    pub(super) bytes_per_frame: u32,
    pub(super) channels: u8,
    pub(super) ignore: bool,
    /// Index of the sink the stream plays on, and whether it plays on the
    /// default sink only because the chosen one is missing.
    pub(super) sink_idx: u32,
    pub(super) fallback: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            source: ptr::null_mut(),
            stream: None,
            device: None,
            speakers: 0,
            format: 0,
            samples_per_sec: 0,
            bytes_per_frame: 0,
            channels: 0,
            ignore: false,
            sink_idx: 0,
            fallback: false,
        }
    }
}

impl Config {
    pub(super) fn sample_spec(&self) -> pa_sample_spec {
        pa_sample_spec {
            format: self.format,
            rate: self.samples_per_sec,
            channels: self.channels,
        }
    }
}

/// What the capture callback works on.
pub(super) struct Playback {
    pub(super) attr: pa_buffer_attr,
    pub(super) packets: u64,
    pub(super) frames: u64,
    /// Audio the server has not asked for yet.
    pub(super) new_data: VecDeque<u8>,
    /// `audio_resampler_t *`.
    pub(super) resampler: *mut c_void,
    /// The resampler's own planes, valid until it resamples again.
    pub(super) resampled: [*mut u8; MAX_AV_PLANES],
    pub(super) resampled_frames: u32,
    /// What a stall left queued is dropped: from `new_data`, and the rest by
    /// writing the next data that much earlier in the server's buffer.
    pub(super) backlog: Backlog,
    pub(super) rewind: usize,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            attr: pa_buffer_attr::default(),
            packets: 0,
            frames: 0,
            new_data: VecDeque::new(),
            resampler: ptr::null_mut(),
            resampled: [ptr::null_mut(); MAX_AV_PLANES],
            resampled_frames: 0,
            backlog: Backlog::default(),
            rewind: 0,
        }
    }
}

/// `struct audio_monitor`. The lock stays with the allocation when a reset
/// installs a new configuration in it.
#[derive(Default)]
pub(super) struct AudioMonitor {
    pub(super) playback_lock: RawLock,
    pub(super) config: UnsafeCell<Config>,
    pub(super) playback: UnsafeCell<Playback>,
    /// A number no other opening has. Outside [`Config`]: a reset gives a
    /// playing monitor a new one under `monitoring_mutex` while its capture
    /// callback still reads the configuration (#7981).
    pub(super) opening: AtomicU64,
}
