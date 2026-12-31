//! The public lifecycle and the send glue of the preload cache
//! (`media-playback/cache-life.h`, step 6c of #7691): what `mp_cache_init()`
//! gives the inner media and the order in which it sets the cache up and
//! starts its thread, the order in which `mp_cache_free()` stops the thread
//! and releases the cache, the requests of `mp_cache_play()`,
//! `mp_cache_play_pause()`, `mp_cache_preload_frame()`, `mp_cache_stop()`
//! and `mp_cache_seek()`, the getters `mp_cache_get_current_time()`,
//! `mp_cache_get_frames()` and `mp_cache_get_duration()`, the dispatch of
//! the cache thread's next video and audio frame, the warning of an invalid
//! seek, and the plane layout of a cached audio segment (`fill_audio()`).
//!
//! All but the layout call the cache only through [`CacheLifeHost`]:
//! pthread, `os_sem`, `os_event`, the inner media, the frame copies and
//! frees, the requests to the cache thread (`mp_control_*()`), the cursor,
//! the callbacks and the log stay in `cache.c.h`, which implements it for the
//! hybrid build through a C table (see [`crate::ffi::cache_life`]). The
//! requests and the preload gates are those of the media
//! ([`crate::media_life`]).

use crate::cursor::{Next, Send};
use crate::decode::NO_PTS;
use crate::media_life::{
    KILL, LifeCommand, LifePreload, NO_MUTEX, NO_SEMAPHORE, NO_THREAD, NO_WAKE, PRELOAD, STOP,
};

/// `struct mp_cache_inner`: what the inner media is given in place of the
/// caller's info.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheInner {
    /// The cache's own fill callbacks, with the cache as their opaque.
    pub fill_callbacks: bool,
    /// The caller's preload, seek and stop callbacks.
    pub keep_preload_cb: bool,
    pub keep_seek_cb: bool,
    pub keep_stop_cb: bool,
    pub full_decode: bool,
}

/// What the inner media of a cache is given: the cache fills itself from a
/// full decode, and only the cache sends to the caller's callbacks.
pub const INNER: CacheInner = CacheInner {
    fill_callbacks: true,
    keep_preload_cb: false,
    keep_seek_cb: false,
    keep_stop_cb: false,
    full_decode: true,
};

/// `struct mp_cache_media`: what the cache reads of the opened inner media
/// (the header's duration, [`NO_PTS`](crate::decode::NO_PTS) without one), and keeps of it (its
/// own duration).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheMedia {
    pub duration: i64,
    pub has_video: bool,
    pub has_audio: bool,
}

/// `struct mp_cache_position`: what [`current_time`] reads under the mutex.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CachePosition {
    pub base_pts: i64,
    pub speed: i32,
}

/// `MP_CACHE_AUDIO_PLANES` (`MAX_AV_PLANES`): the most planes a cached audio
/// segment has.
pub const AUDIO_PLANES: usize = 8;

/// `struct mp_cache_audio_layout`: where each plane of a cached audio
/// segment is copied in its one allocation, and how many bytes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioLayout {
    /// The planes copied.
    pub planes: usize,
    pub offset: [usize; AUDIO_PLANES],
    pub size: [usize; AUDIO_PLANES],
}

/// The steps of the cache the lifecycle calls
/// (`struct mp_cache_life_host`).
pub trait CacheLifeHost {
    /// `pthread_mutex_init_value()`, so a free after a failed init can lock.
    fn init_mutex_value(&mut self);
    /// `mp_media_init()` of the inner media with the caller's info, changed
    /// as `inner` says; `false` when it failed.
    fn init_media(&mut self, inner: CacheInner) -> bool;
    /// `mp_media_init2()`: opens the inner media; `false` when it failed.
    fn open_media(&mut self) -> bool;
    /// Keeps the callbacks and the options of the caller's info.
    fn keep_callbacks(&mut self);
    /// The opened inner media.
    fn media(&mut self) -> CacheMedia;
    fn keep_media(&mut self, media: CacheMedia);
    /// Sets the clock base of every cache, once.
    fn start_clock(&mut self);
    /// `pthread_mutex_init()`; `false` when it failed.
    fn init_mutex(&mut self) -> bool;
    /// `os_sem_init()`; `false` when it failed.
    fn init_sem(&mut self) -> bool;
    /// `os_event_init()`; `false` when it failed.
    fn init_wake(&mut self) -> bool;
    /// The warning for [`NO_MUTEX`](crate::media_life::NO_MUTEX) .. [`NO_THREAD`](crate::media_life::NO_THREAD).
    fn log_failed(&mut self, failure: i32);
    /// Copies the path and the format name.
    fn copy_source(&mut self);
    /// `pthread_create()` of the cache thread; `false` when it failed.
    fn create_thread(&mut self) -> bool;
    fn set_thread_valid(&mut self);

    fn lock(&mut self);
    fn unlock(&mut self);
    /// Wakes the cache thread.
    fn wake(&mut self);
    /// The `mp_control_*()` of the request, with the mutex held.
    fn control(&mut self, command: LifeCommand);
    fn preload(&mut self) -> LifePreload;

    fn thread_valid(&mut self) -> bool;
    /// `pthread_join()` of the cache thread.
    fn join(&mut self);
    /// `mp_media_free()` of the inner media.
    fn free_media(&mut self);
    fn video_count(&mut self) -> usize;
    /// `obs_source_frame_free()` of cached video frame `index`.
    fn free_video_frame(&mut self, index: usize);
    fn audio_count(&mut self) -> usize;
    /// `bfree()` of the data of cached audio segment `index`.
    fn free_audio_segment(&mut self, index: usize);
    /// `da_free()` of both arrays.
    fn free_arrays(&mut self);
    /// Frees the path and the format name.
    fn free_strings(&mut self);
    fn destroy_mutex(&mut self);
    fn destroy_sem(&mut self);
    fn has_wake(&mut self) -> bool;
    fn destroy_wake(&mut self);
    /// Clears the cache.
    fn clear(&mut self);

    /// With the mutex held.
    fn position(&mut self) -> CachePosition;
    /// With the mutex held.
    fn frames(&mut self) -> i64;
    /// With the mutex held.
    fn duration(&mut self) -> i64;

    /// `mp_cache_cursor_next_video()`.
    fn next_video(&mut self, preload: bool) -> Next;
    /// `mp_cache_cursor_next_audio()`.
    fn next_audio(&mut self) -> Next;
    fn has_video_cb(&mut self) -> bool;
    fn has_audio_cb(&mut self) -> bool;
    /// A copy of cached frame `next.index` with `next.timestamp` to the
    /// callback of `next.send`: the video, the seek or the preload callback.
    fn send_video(&mut self, next: Next);
    /// A copy of cached segment `next.index` with `next.timestamp` to the
    /// audio callback.
    fn send_audio(&mut self, next: Next);
    /// `mp_cache_cursor_video_sent()`, with the mutex held.
    fn video_sent(&mut self);
    /// `mp_cache_cursor_audio_sent()`, with the mutex held.
    fn audio_sent(&mut self);
    /// `mp_cache_cursor_seek()` to `pos`, with the mutex held; `false` past
    /// the end.
    fn seek(&mut self, pos: i64) -> bool;
    fn log_invalid_seek(&mut self);
}

/// `mp_cache_init_internal()`: the mutex, the semaphore, the wake event, the
/// source, then the thread.
fn init_internal<H: CacheLifeHost>(host: &mut H) -> bool {
    if !host.init_mutex() {
        host.log_failed(NO_MUTEX);
        return false;
    }
    if !host.init_sem() {
        host.log_failed(NO_SEMAPHORE);
        return false;
    }
    if !host.init_wake() {
        host.log_failed(NO_WAKE);
        return false;
    }

    host.copy_source();

    if !host.create_thread() {
        host.log_failed(NO_THREAD);
        return false;
    }

    host.set_thread_valid();
    true
}

/// `mp_cache_life_init()` (`mp_cache_init()`): opens the inner media with
/// [`INNER`], keeps the caller's callbacks and what the media has (no
/// duration in the header is 0), then starts the clock and the thread; on
/// any failure releases the cache again ([`free`]) and gives `false`.
pub fn init<H: CacheLifeHost>(host: &mut H) -> bool {
    host.init_mutex_value();

    if !host.init_media(INNER) {
        free(host);
        return false;
    }
    if !host.open_media() {
        free(host);
        return false;
    }

    host.keep_callbacks();

    let mut media = host.media();
    if media.duration == NO_PTS {
        media.duration = 0;
    }
    host.keep_media(media);

    host.start_clock();

    if !init_internal(host) {
        free(host);
        return false;
    }

    true
}

/// `mp_cache_life_command()`: the request under the mutex, then the wake.
pub fn command<H: CacheLifeHost>(host: &mut H, command: LifeCommand) {
    host.lock();
    host.control(command);
    host.unlock();

    host.wake();
}

/// `mp_cache_life_free()` (`mp_cache_free()`): stops and ends the cache
/// thread (only a thread that was started is joined), then releases the
/// inner media, every cached frame and segment, and the cache.
pub fn free<H: CacheLifeHost>(host: &mut H) {
    command(host, LifeCommand::of(STOP));

    if host.thread_valid() {
        command(host, LifeCommand::of(KILL));
        host.join();
    }

    host.free_media();

    for i in 0..host.video_count() {
        host.free_video_frame(i);
    }
    for i in 0..host.audio_count() {
        host.free_audio_segment(i);
    }
    host.free_arrays();

    host.free_strings();
    host.destroy_mutex();
    host.destroy_sem();
    if host.has_wake() {
        host.destroy_wake();
    }
    host.clear();
}

/// `mp_cache_life_preload_frame()`: the request only with a preload
/// request, a thread and a preload callback.
pub fn preload_frame<H: CacheLifeHost>(host: &mut H) {
    let gates = host.preload();

    if gates.request_preload && gates.thread_valid && gates.has_preload_cb {
        command(host, LifeCommand::of(PRELOAD));
    }
}

/// `mp_cache_life_current_time()`: in milliseconds of the media, the base
/// pts (nanoseconds, scaled by the speed) unscaled.
pub fn current_time<H: CacheLifeHost>(host: &mut H) -> i64 {
    host.lock();
    let p = host.position();
    let t = p.base_pts.wrapping_mul(i64::from(p.speed)) / 100_000_000;
    host.unlock();
    t
}

/// `mp_cache_life_frames()`: the cached frames so far.
pub fn frames<H: CacheLifeHost>(host: &mut H) -> i64 {
    host.lock();
    let n = host.frames();
    host.unlock();
    n
}

/// `mp_cache_life_duration()`.
pub fn duration<H: CacheLifeHost>(host: &mut H) -> i64 {
    host.lock();
    let d = host.duration();
    host.unlock();
    d
}

/// `mp_cache_life_send_video()`: the next video frame, if the cursor has
/// one due, to the video callback (when there is one, and then the cursor
/// moves on under the mutex), or a preloaded frame to the seek or the
/// preload callback.
pub fn send_video<H: CacheLifeHost>(host: &mut H, preload: bool) {
    let next = host.next_video(preload);

    match next.send {
        Send::Frame => {
            if host.has_video_cb() {
                host.send_video(next);
            }

            host.lock();
            host.video_sent();
            host.unlock();
        }
        Send::Seek | Send::Preload => host.send_video(next),
        Send::None => {}
    }
}

/// `mp_cache_life_send_audio()`: the next audio segment, if the cursor has
/// one due, to the audio callback (when there is one), then the cursor moves
/// on under the mutex.
pub fn send_audio<H: CacheLifeHost>(host: &mut H) {
    let next = host.next_audio();

    if next.send != Send::Frame {
        return;
    }

    if host.has_audio_cb() {
        host.send_audio(next);
    }

    host.lock();
    host.audio_sent();
    host.unlock();
}

/// `mp_cache_life_seek_to()`: the cursor's seek under the mutex, and the
/// warning after the unlock when `pos` is past the end.
pub fn seek_to<H: CacheLifeHost>(host: &mut H, pos: i64) {
    host.lock();
    let valid = host.seek(pos);
    host.unlock();

    if !valid {
        host.log_invalid_seek();
    }
}

/// `mp_cache_life_audio_layout()` (`fill_audio()`): where the `planes`
/// planes of a segment of `frames` frames go in one allocation of `total`
/// bytes. Planar audio (more than one plane): each plane after the one
/// before, `bytes_per_channel * frames` bytes each, at most
/// [`AUDIO_PLANES`]; else all `total` bytes in one copy.
#[must_use]
pub const fn audio_layout(
    planes: usize,
    total: usize,
    bytes_per_channel: usize,
    frames: u32,
) -> AudioLayout {
    let mut layout = AudioLayout {
        planes: 1,
        offset: [0; AUDIO_PLANES],
        size: [0; AUDIO_PLANES],
    };

    if planes > 1 {
        let size = bytes_per_channel.wrapping_mul(frames as usize);
        let planes = if planes > AUDIO_PLANES {
            AUDIO_PLANES
        } else {
            planes
        };
        let mut out = 0_usize;
        let mut i = 0;
        while i < planes {
            layout.offset[i] = out;
            layout.size[i] = size;
            out = out.wrapping_add(size);
            i += 1;
        }
        layout.planes = planes;
    } else {
        layout.size[0] = total;
    }

    layout
}
