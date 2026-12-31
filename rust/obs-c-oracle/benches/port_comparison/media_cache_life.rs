//! `shared/media-playback/media-playback/cache-life.c.h`: what the preload
//! cache does for each frame it plays and what a media source asks of it
//! (1000 times: the next video frame and audio segment sent, then the
//! current time, the frame count and the duration), on a cache whose steps
//! only count and answer.

use core::ffi::c_void;

use criterion::Criterion;
use obs_c_oracle::media_cache_life::{
    oracle_mp_cache_life_current_time, oracle_mp_cache_life_duration, oracle_mp_cache_life_frames,
    oracle_mp_cache_life_send_audio, oracle_mp_cache_life_send_video,
};
use obs_media_playback::cache_life::{CacheInner, CacheMedia, CachePosition};
use obs_media_playback::cursor::{Next, Send};
use obs_media_playback::ffi::cache_life::{
    MpCacheLifeHost, mp_cache_life_current_time, mp_cache_life_duration, mp_cache_life_frames,
    mp_cache_life_send_audio, mp_cache_life_send_video,
};
use obs_media_playback::media_life::{LifeCommand, LifePreload};

const FRAMES: u64 = 1000;

/// # Safety
///
/// `o` is the step count of the table, used by no one else during the run.
unsafe fn count(o: *mut c_void) -> u64 {
    // SAFETY: the caller's contract.
    unsafe {
        *o.cast::<u64>() += 1;
        *o.cast::<u64>()
    }
}

macro_rules! steps {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $ret:ty = |$n:ident| $value:expr;)*) => {
        $(
            unsafe extern "C" fn $name(o: *mut c_void $(, $arg: $ty)*) -> $ret {
                $(let _ = $arg;)*
                // SAFETY: the table's opaque is the count.
                let $n = unsafe { count(o) };
                $value
            }
        )*
    };
}

steps! {
    no_op() -> () = |_n| ();
    yes() -> bool = |_n| true;
    init_media(inner: CacheInner) -> bool = |_n| true;
    media() -> CacheMedia = |_n| CacheMedia::default();
    keep_media(media: CacheMedia) -> () = |_n| ();
    log_failed(failure: i32) -> () = |_n| ();
    control(command: LifeCommand) -> () = |_n| ();
    preload() -> LifePreload = |_n| LifePreload::default();
    zero() -> usize = |_n| 0;
    free_at(index: usize) -> () = |_n| ();
    position() -> CachePosition = |n| CachePosition {
        base_pts: i64::try_from(n).unwrap_or(0) * 1_000_000,
        speed: 100,
    };
    count_i64() -> i64 = |n| i64::try_from(n).unwrap_or(0);
    next_video(preload: bool) -> Next = |n| Next {
        send: if n % 2 == 0 { Send::Frame } else { Send::None },
        index: 0,
        timestamp: n,
    };
    next_audio() -> Next = |n| Next {
        send: Send::Frame,
        index: 0,
        timestamp: n,
    };
    send(next: Next) -> () = |_n| ();
    seek(pos: i64) -> bool = |_n| true;
}

fn table(steps: &mut u64) -> MpCacheLifeHost {
    MpCacheLifeHost {
        opaque: (&raw mut *steps).cast(),
        init_mutex_value: no_op,
        init_media,
        open_media: yes,
        keep_callbacks: no_op,
        media,
        keep_media,
        start_clock: no_op,
        init_mutex: yes,
        init_sem: yes,
        init_wake: yes,
        log_failed,
        copy_source: no_op,
        create_thread: yes,
        set_thread_valid: no_op,
        lock: no_op,
        unlock: no_op,
        wake: no_op,
        control,
        preload,
        thread_valid: yes,
        join: no_op,
        free_media: no_op,
        video_count: zero,
        free_video_frame: free_at,
        audio_count: zero,
        free_audio_segment: free_at,
        free_arrays: no_op,
        free_strings: no_op,
        destroy_mutex: no_op,
        destroy_sem: no_op,
        has_wake: yes,
        destroy_wake: no_op,
        clear: no_op,
        position,
        frames: count_i64,
        duration: count_i64,
        next_video,
        next_audio,
        has_video_cb: yes,
        has_audio_cb: yes,
        send_video: send,
        send_audio: send,
        video_sent: no_op,
        audio_sent: no_op,
        seek,
        log_invalid_seek: no_op,
    }
}

/// The entries of one build.
struct Entries {
    send_video: unsafe fn(*const MpCacheLifeHost, bool),
    send_audio: unsafe fn(*const MpCacheLifeHost),
    getters: [unsafe fn(*const MpCacheLifeHost) -> i64; 3],
}

fn playing(entries: &Entries) -> (u64, i64) {
    let mut steps = 0_u64;
    let host = table(&mut steps);
    let mut sum = 0_i64;
    for _ in 0..FRAMES {
        // SAFETY: every pointer is set and `steps` outlives the calls.
        unsafe {
            (entries.send_video)(&raw const host, false);
            (entries.send_audio)(&raw const host);
            for get in entries.getters {
                sum = sum.wrapping_add(get(&raw const host));
            }
        }
    }
    (steps, sum)
}

pub fn benchmarks(criterion: &mut Criterion) {
    // SAFETY (every entry): the table's pointers are all set (playing()); the
    // oracle's struct mp_cache_life_host has this layout (the Tier 3 layout
    // test).
    let rust = Entries {
        send_video: |h, p| unsafe { mp_cache_life_send_video(h, p) },
        send_audio: |h| unsafe { mp_cache_life_send_audio(h) },
        getters: [
            |h| unsafe { mp_cache_life_current_time(h) },
            |h| unsafe { mp_cache_life_frames(h) },
            |h| unsafe { mp_cache_life_duration(h) },
        ],
    };
    let original = Entries {
        send_video: |h, p| unsafe { oracle_mp_cache_life_send_video(h.cast(), p) },
        send_audio: |h| unsafe { oracle_mp_cache_life_send_audio(h.cast()) },
        getters: [
            |h| unsafe { oracle_mp_cache_life_current_time(h.cast()) },
            |h| unsafe { oracle_mp_cache_life_frames(h.cast()) },
            |h| unsafe { oracle_mp_cache_life_duration(h.cast()) },
        ],
    };
    super::pair(
        criterion,
        "media_cache_life/1000_frames_sent_and_reads",
        || playing(&rust),
        || playing(&original),
    );
}
