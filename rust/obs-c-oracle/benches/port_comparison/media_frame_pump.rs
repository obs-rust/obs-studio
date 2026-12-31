//! `shared/media-playback/media-playback/frame-pump.c.h`: the frames of one
//! second of 60 fps playback with video and audio, each prepared after one
//! round of reading and decoding, on a media whose steps only count and
//! answer.

use core::ffi::c_void;

use criterion::Criterion;
use obs_c_oracle::media_frame_pump::oracle_mp_frame_pump_prepare;
use obs_media_playback::ffi::frame_pump::{MpFrameHost, mp_frame_pump_prepare};
use obs_media_playback::frame_pump::{Facts, Packet};

const FRAMES: u32 = 60;

#[derive(Default)]
struct Counter {
    readies: u32,
    steps: u32,
}

/// # Safety
///
/// `o` is the `Counter` of the table, used by no one else during the pump.
unsafe fn counter<'a>(o: *mut c_void) -> &'a mut Counter {
    // SAFETY: the caller's contract.
    let c = unsafe { &mut *o.cast::<Counter>() };
    c.steps += 1;
    c
}

macro_rules! steps {
    ($($name:ident() -> $ret:ty = $body:expr;)*) => {
        $(
            unsafe extern "C" fn $name(o: *mut c_void) -> $ret {
                // SAFETY: the table's opaque is the counter.
                let c = unsafe { counter(o) };
                let body: fn(&mut Counter) -> $ret = $body;
                body(c)
            }
        )*
    };
}

steps! {
    facts() -> Facts = |_| Facts {
        has_video: true,
        has_audio: true,
        is_local_file: true,
        has_video_cb: true,
    };
    seeking_paused() -> bool = |_| false;
    // each frame: not ready, one round, then ready (twice)
    ready() -> bool = |c| {
        c.readies += 1;
        c.readies % 3 != 1
    };
    eof() -> bool = |_| false;
    set_eof() -> () = |_| ();
    next_packet() -> Packet = |_| Packet::Read;
    clear_frame() -> () = |_| ();
    video_ready() -> bool = |_| true;
    clear_scaled() -> () = |_| ();
    decode_video() -> bool = |_| true;
    decode_audio() -> bool = |_| true;
    seek_exact() -> bool = |_| false;
    drop_video() -> () = |_| ();
    drop_audio() -> () = |_| ();
    clear_seek_exact() -> () = |_| ();
    check_scaling() -> bool = |_| true;
    scale_pending() -> bool = |_| true;
    keyed() -> bool = |_| true;
    scale() -> () = |_| ();
}

fn table(c: &mut Counter) -> MpFrameHost {
    MpFrameHost {
        opaque: core::ptr::from_mut(c).cast(),
        facts,
        seeking_paused,
        ready,
        eof,
        set_eof,
        next_packet,
        clear_frame,
        video_ready,
        clear_scaled,
        decode_video,
        decode_audio,
        seek_exact,
        drop_video,
        drop_audio,
        clear_seek_exact,
        check_scaling,
        scale_pending,
        keyed,
        scale,
    }
}

fn second(prepare: unsafe fn(*const MpFrameHost) -> bool) -> (bool, u32) {
    let mut c = Counter::default();
    let host = table(&mut c);
    let mut ok = true;
    for _ in 0..FRAMES {
        // SAFETY: every pointer is set and `c` outlives the call.
        ok &= unsafe { prepare(&raw const host) };
    }
    (ok, c.steps)
}

pub fn benchmarks(criterion: &mut Criterion) {
    super::pair(
        criterion,
        "media_frame_pump/60fps_second",
        // SAFETY: every pointer of the table is set (table()).
        || second(|h| unsafe { mp_frame_pump_prepare(h) }),
        // SAFETY: the oracle's struct mp_frame_host has this layout (the
        // Tier 3 layout test).
        || second(|h| unsafe { oracle_mp_frame_pump_prepare(h.cast()) }),
    );
}
