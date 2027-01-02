//! `shared/media-playback/media-playback/frame-build.c.h`: the frames of one
//! second of 60 fps playback, each a local 1080p I420 video frame and an
//! audio frame built and sent, on a media whose steps only count and answer.

use core::ffi::c_void;
use core::ptr;

use criterion::Criterion;
use obs_c_oracle::media_frame_build::{oracle_mp_frame_build_audio, oracle_mp_frame_build_video};
use obs_media_playback::ffi::frame_build::{
    MpBuildAudioHost, MpBuildVideoHost, mp_frame_build_audio, mp_frame_build_video,
};
use obs_media_playback::frame_build::{
    Audio, AudioFacts, AudioFrame, Fields, MAX_PLANES, Planes, SrcPlanes, Target, VideoFacts,
    VideoFrame,
};
use obs_media_playback::frame_format::{av, obs};

const FRAMES: u32 = 60;

#[derive(Default)]
struct Counter {
    steps: u32,
}

/// # Safety
///
/// `o` is the `Counter` of the table, used by no one else during the build.
unsafe fn counter<'a>(o: *mut c_void) -> &'a mut Counter {
    // SAFETY: the caller's contract.
    let c = unsafe { &mut *o.cast::<Counter>() };
    c.steps += 1;
    c
}

fn plane(n: usize) -> *mut u8 {
    ptr::without_provenance_mut(n)
}

// SAFETY (every step): the table's opaque is the counter; pointer arguments
// are only counted.
unsafe extern "C" fn a_facts(o: *mut c_void) -> AudioFacts {
    unsafe { counter(o) };
    AudioFacts {
        frame_ready: true,
        has_cb: true,
        ..AudioFacts::default()
    }
}
unsafe extern "C" fn a_frame(o: *mut c_void) -> AudioFrame {
    unsafe { counter(o) };
    let mut data = [ptr::null_mut(); MAX_PLANES];
    data[0] = plane(0x1000);
    data[1] = plane(0x2000);
    AudioFrame {
        data,
        sample_rate: 48_000,
        channels: 2,
        format: av::SAMPLE_FMT_FLTP,
        nb_samples: 800,
    }
}
unsafe extern "C" fn a_clear_ready(o: *mut c_void) {
    unsafe { counter(o) };
}
unsafe extern "C" fn a_send(o: *mut c_void, _: *const Audio) {
    unsafe { counter(o) };
}
unsafe extern "C" fn v_facts(o: *mut c_void) -> VideoFacts {
    unsafe { counter(o) };
    VideoFacts {
        frame_ready: true,
        has_cb: true,
        is_local_file: true,
        scale_format: av::PIX_FMT_YUV420P,
        cur_format: obs::VIDEO_FORMAT_I420,
        cur_space: obs::VIDEO_CS_709,
        ..VideoFacts::default()
    }
}
unsafe extern "C" fn v_frame(o: *mut c_void) -> VideoFrame {
    unsafe { counter(o) };
    let mut planes = SrcPlanes::default();
    planes.data[..3].copy_from_slice(&[plane(0x10_0000), plane(0x30_0000), plane(0x40_0000)]);
    planes.linesize[..3].copy_from_slice(&[1920, 960, 960]);
    VideoFrame {
        planes,
        width: 1920,
        height: 1080,
        colorspace: av::COL_SPC_BT709,
        color_trc: 1,
        color_primaries: 1,
        color_range: 1,
    }
}
unsafe extern "C" fn v_none(o: *mut c_void) {
    unsafe { counter(o) };
}
unsafe extern "C" fn v_set_output(o: *mut c_void, _: i64, _: i64) {
    unsafe { counter(o) };
}
unsafe extern "C" fn v_log(o: *mut c_void, _: i32, _: i32) {
    unsafe { counter(o) };
}
unsafe extern "C" fn v_true(o: *mut c_void) -> bool {
    unsafe { counter(o) };
    true
}
unsafe extern "C" fn v_scaled(o: *mut c_void) -> SrcPlanes {
    unsafe { counter(o) };
    SrcPlanes::default()
}
unsafe extern "C" fn v_set_planes(o: *mut c_void, _: *const Planes, _: usize) {
    unsafe { counter(o) };
}
unsafe extern "C" fn v_set_color(o: *mut c_void, _: u32, _: u32, _: u32) -> bool {
    unsafe { counter(o) };
    true
}
unsafe extern "C" fn v_set_fields(o: *mut c_void, _: *const Fields) {
    unsafe { counter(o) };
}
unsafe extern "C" fn v_send(o: *mut c_void, _: Target) {
    unsafe { counter(o) };
}

fn tables(c: &mut Counter) -> (MpBuildAudioHost, MpBuildVideoHost) {
    let opaque = ptr::from_mut(c).cast();
    (
        MpBuildAudioHost {
            opaque,
            facts: a_facts,
            clear_ready: a_clear_ready,
            frame: a_frame,
            send: a_send,
        },
        MpBuildVideoHost {
            opaque,
            facts: v_facts,
            clear_ready: v_none,
            frame: v_frame,
            set_output: v_set_output,
            clear_scaled: v_none,
            log_zero_size: v_log,
            scale: v_true,
            scaled: v_scaled,
            set_planes: v_set_planes,
            set_color: v_set_color,
            clear_format: v_none,
            set_fields: v_set_fields,
            is_keyframe: v_true,
            set_keyed: v_none,
            send: v_send,
        },
    )
}

type Build = (
    unsafe fn(*const MpBuildAudioHost),
    unsafe fn(*const MpBuildVideoHost, bool),
);

fn second((audio, video): Build) -> u32 {
    let mut c = Counter::default();
    let (a, v) = tables(&mut c);
    for _ in 0..FRAMES {
        // SAFETY: every pointer is set and `c` outlives the calls.
        unsafe {
            video(&raw const v, false);
            audio(&raw const a);
        }
    }
    c.steps
}

pub fn benchmarks(criterion: &mut Criterion) {
    super::pair(
        criterion,
        "media_frame_build/60fps_second",
        // SAFETY: every pointer of the tables is set (tables()).
        || {
            second((
                |h| unsafe { mp_frame_build_audio(h) },
                |h, p| unsafe { mp_frame_build_video(h, p) },
            ))
        },
        // SAFETY: the oracle's structs have this layout (the Tier 3 layout
        // test).
        || {
            second((
                |h| unsafe { oracle_mp_frame_build_audio(h.cast()) },
                |h, p| unsafe { oracle_mp_frame_build_video(h.cast(), p) },
            ))
        },
    );
}
