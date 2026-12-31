//! `shared/media-playback/media-playback/open-seek.c.h`: the seeks of one
//! second of scrubbing at 60 per second through a paused local file with
//! video and audio, each preloading its first frame, on a media whose steps
//! only count and answer.

use core::ffi::c_void;

use criterion::Criterion;
use obs_c_oracle::media_open_seek::oracle_mp_open_seek_seek;
use obs_media_playback::ffi::open_seek::{MpSeekHost, mp_open_seek_seek};
use obs_media_playback::open_seek::SeekFacts;

const SEEKS: i64 = 60;

/// # Safety
///
/// `o` is the step count of the table, used by no one else during the seek.
unsafe fn count(o: *mut c_void) {
    // SAFETY: the caller's contract.
    unsafe { *o.cast::<u32>() += 1 };
}

macro_rules! steps {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $ret:ty = $value:expr;)*) => {
        $(
            unsafe extern "C" fn $name(o: *mut c_void $(, $arg: $ty)*) -> $ret {
                $(let _ = $arg;)*
                // SAFETY: the table's opaque is the count.
                unsafe { count(o) };
                $value
            }
        )*
    };
}

steps! {
    facts() -> SeekFacts = SeekFacts {
        has_duration: true,
        is_local_file: true,
        has_video: true,
        has_audio: true,
        seek_next_ts: true,
        paused: true,
        has_preload_cb: true,
    };
    seek_frame(pos: i64, backward: bool) -> i32 = 0;
    log_seek_failed(err: i32) -> () = ();
    clear_eof() -> () = ();
    set_target(exact: bool, pos: i64) -> () = ();
    flush_video() -> () = ();
    clear_scaled() -> () = ();
    prepare() -> bool = true;
    preload() -> () = ();
    flush_audio() -> () = ();
}

fn second(seek: unsafe fn(*const MpSeekHost, i64)) -> u32 {
    let mut steps = 0_u32;
    let host = MpSeekHost {
        opaque: (&raw mut steps).cast(),
        facts,
        seek_frame,
        log_seek_failed,
        clear_eof,
        set_target,
        flush_video,
        clear_scaled,
        prepare,
        preload,
        flush_audio,
    };
    for i in 0..SEEKS {
        // SAFETY: every pointer is set and `steps` outlives the call.
        unsafe { seek(&raw const host, i * 16_667) };
    }
    steps
}

pub fn benchmarks(criterion: &mut Criterion) {
    super::pair(
        criterion,
        "media_open_seek/60_paused_seeks",
        // SAFETY: every pointer of the table is set (second()).
        || second(|h, pos| unsafe { mp_open_seek_seek(h, pos, true) }),
        // SAFETY: the oracle's struct mp_seek_host has this layout (the Tier 3
        // layout test).
        || second(|h, pos| unsafe { oracle_mp_open_seek_seek(h.cast(), pos, true) }),
    );
}
