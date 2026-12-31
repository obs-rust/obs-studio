//! `mp_cache_life_init()`, `mp_cache_life_free()`,
//! `mp_cache_life_command()`, `mp_cache_life_preload_frame()`,
//! `mp_cache_life_current_time()`, `mp_cache_life_frames()`,
//! `mp_cache_life_duration()`, `mp_cache_life_send_video()`,
//! `mp_cache_life_send_audio()`, `mp_cache_life_seek_to()` and
//! `mp_cache_life_audio_layout()` of `media-playback/cache-life.h`, which
//! `cache.c.h` calls in the hybrid build; see [`crate::cache_life`].
//!
//! # Safety
//!
//! `host` points to a `struct mp_cache_life_host` whose function pointers
//! are all set, valid for the whole call, and each is safe to call with its
//! `opaque` on the calling thread for as long as the call runs: `cache.c.h`
//! builds the table on the stack of the thread that calls. `next_video` and
//! `next_audio` give a valid `enum mp_cache_send` (the cursor's).

use core::ffi::c_void;

use crate::cache_life::{
    AudioLayout, CacheInner, CacheLifeHost, CacheMedia, CachePosition, audio_layout, command,
    current_time, duration, frames, free, init, preload_frame, seek_to, send_audio, send_video,
};
use crate::cursor::Next;
use crate::media_life::{LifeCommand, LifePreload};

/// `struct mp_cache_life_host`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MpCacheLifeHost {
    pub opaque: *mut c_void,
    pub init_mutex_value: unsafe extern "C" fn(*mut c_void),
    pub init_media: unsafe extern "C" fn(*mut c_void, CacheInner) -> bool,
    pub open_media: unsafe extern "C" fn(*mut c_void) -> bool,
    pub keep_callbacks: unsafe extern "C" fn(*mut c_void),
    pub media: unsafe extern "C" fn(*mut c_void) -> CacheMedia,
    pub keep_media: unsafe extern "C" fn(*mut c_void, CacheMedia),
    pub start_clock: unsafe extern "C" fn(*mut c_void),
    pub init_mutex: unsafe extern "C" fn(*mut c_void) -> bool,
    pub init_sem: unsafe extern "C" fn(*mut c_void) -> bool,
    pub init_wake: unsafe extern "C" fn(*mut c_void) -> bool,
    pub log_failed: unsafe extern "C" fn(*mut c_void, i32),
    pub copy_source: unsafe extern "C" fn(*mut c_void),
    pub create_thread: unsafe extern "C" fn(*mut c_void) -> bool,
    pub set_thread_valid: unsafe extern "C" fn(*mut c_void),
    pub lock: unsafe extern "C" fn(*mut c_void),
    pub unlock: unsafe extern "C" fn(*mut c_void),
    pub wake: unsafe extern "C" fn(*mut c_void),
    pub control: unsafe extern "C" fn(*mut c_void, LifeCommand),
    pub preload: unsafe extern "C" fn(*mut c_void) -> LifePreload,
    pub thread_valid: unsafe extern "C" fn(*mut c_void) -> bool,
    pub join: unsafe extern "C" fn(*mut c_void),
    pub free_media: unsafe extern "C" fn(*mut c_void),
    pub video_count: unsafe extern "C" fn(*mut c_void) -> usize,
    pub free_video_frame: unsafe extern "C" fn(*mut c_void, usize),
    pub audio_count: unsafe extern "C" fn(*mut c_void) -> usize,
    pub free_audio_segment: unsafe extern "C" fn(*mut c_void, usize),
    pub free_arrays: unsafe extern "C" fn(*mut c_void),
    pub free_strings: unsafe extern "C" fn(*mut c_void),
    pub destroy_mutex: unsafe extern "C" fn(*mut c_void),
    pub destroy_sem: unsafe extern "C" fn(*mut c_void),
    pub has_wake: unsafe extern "C" fn(*mut c_void) -> bool,
    pub destroy_wake: unsafe extern "C" fn(*mut c_void),
    pub clear: unsafe extern "C" fn(*mut c_void),
    pub position: unsafe extern "C" fn(*mut c_void) -> CachePosition,
    pub frames: unsafe extern "C" fn(*mut c_void) -> i64,
    pub duration: unsafe extern "C" fn(*mut c_void) -> i64,
    pub next_video: unsafe extern "C" fn(*mut c_void, bool) -> Next,
    pub next_audio: unsafe extern "C" fn(*mut c_void) -> Next,
    pub has_video_cb: unsafe extern "C" fn(*mut c_void) -> bool,
    pub has_audio_cb: unsafe extern "C" fn(*mut c_void) -> bool,
    pub send_video: unsafe extern "C" fn(*mut c_void, Next),
    pub send_audio: unsafe extern "C" fn(*mut c_void, Next),
    pub video_sent: unsafe extern "C" fn(*mut c_void),
    pub audio_sent: unsafe extern "C" fn(*mut c_void),
    pub seek: unsafe extern "C" fn(*mut c_void, i64) -> bool,
    pub log_invalid_seek: unsafe extern "C" fn(*mut c_void),
}

/// The C table as a [`CacheLifeHost`].
struct CCacheLifeHost(MpCacheLifeHost);

/// Each method calls the table entry of its name with the table's opaque.
macro_rules! entries {
    ($($name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)?;)*) => {
        $(
            fn $name(&mut self $(, $arg: $ty)*) $(-> $ret)? {
                // SAFETY: the module's contract; each call passes the
                // table's own opaque on the thread that called the entry.
                unsafe { (self.0.$name)(self.0.opaque $(, $arg)*) }
            }
        )*
    };
}

impl CacheLifeHost for CCacheLifeHost {
    entries! {
        init_mutex_value();
        init_media(inner: CacheInner) -> bool;
        open_media() -> bool;
        keep_callbacks();
        media() -> CacheMedia;
        keep_media(media: CacheMedia);
        start_clock();
        init_mutex() -> bool;
        init_sem() -> bool;
        init_wake() -> bool;
        log_failed(failure: i32);
        copy_source();
        create_thread() -> bool;
        set_thread_valid();
        lock();
        unlock();
        wake();
        control(command: LifeCommand);
        preload() -> LifePreload;
        thread_valid() -> bool;
        join();
        free_media();
        video_count() -> usize;
        free_video_frame(index: usize);
        audio_count() -> usize;
        free_audio_segment(index: usize);
        free_arrays();
        free_strings();
        destroy_mutex();
        destroy_sem();
        has_wake() -> bool;
        destroy_wake();
        clear();
        position() -> CachePosition;
        frames() -> i64;
        duration() -> i64;
        next_video(preload: bool) -> Next;
        next_audio() -> Next;
        has_video_cb() -> bool;
        has_audio_cb() -> bool;
        send_video(next: Next);
        send_audio(next: Next);
        video_sent();
        audio_sent();
        seek(pos: i64) -> bool;
        log_invalid_seek();
    }
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_life_init(host: *const MpCacheLifeHost) -> bool {
    // SAFETY: the module's contract.
    let mut host = CCacheLifeHost(unsafe { *host });
    init(&mut host)
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_life_free(host: *const MpCacheLifeHost) {
    // SAFETY: the module's contract.
    let mut host = CCacheLifeHost(unsafe { *host });
    free(&mut host);
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_life_command(host: *const MpCacheLifeHost, cmd: LifeCommand) {
    // SAFETY: the module's contract.
    let mut host = CCacheLifeHost(unsafe { *host });
    command(&mut host, cmd);
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_life_preload_frame(host: *const MpCacheLifeHost) {
    // SAFETY: the module's contract.
    let mut host = CCacheLifeHost(unsafe { *host });
    preload_frame(&mut host);
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_life_current_time(host: *const MpCacheLifeHost) -> i64 {
    // SAFETY: the module's contract.
    let mut host = CCacheLifeHost(unsafe { *host });
    current_time(&mut host)
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_life_frames(host: *const MpCacheLifeHost) -> i64 {
    // SAFETY: the module's contract.
    let mut host = CCacheLifeHost(unsafe { *host });
    frames(&mut host)
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_life_duration(host: *const MpCacheLifeHost) -> i64 {
    // SAFETY: the module's contract.
    let mut host = CCacheLifeHost(unsafe { *host });
    duration(&mut host)
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_life_send_video(host: *const MpCacheLifeHost, preload: bool) {
    // SAFETY: the module's contract.
    let mut host = CCacheLifeHost(unsafe { *host });
    send_video(&mut host, preload);
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_life_send_audio(host: *const MpCacheLifeHost) {
    // SAFETY: the module's contract.
    let mut host = CCacheLifeHost(unsafe { *host });
    send_audio(&mut host);
}

/// # Safety
///
/// See the [module](self).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mp_cache_life_seek_to(host: *const MpCacheLifeHost, pos: i64) {
    // SAFETY: the module's contract.
    let mut host = CCacheLifeHost(unsafe { *host });
    seek_to(&mut host, pos);
}

/// `mp_cache_life_audio_layout()`; reads nothing but its arguments.
#[unsafe(no_mangle)]
pub extern "C" fn mp_cache_life_audio_layout(
    planes: usize,
    total: usize,
    bytes_per_channel: usize,
    frames: u32,
) -> AudioLayout {
    audio_layout(planes, total, bytes_per_channel, frames)
}
