//! `shared/media-playback/media-playback/open-options.c.h`: what the media
//! thread asks of FFmpeg for a playlist of inputs, as `media.c.h` asks it:
//! the open options and the RTSP check of each input, and a seek with and
//! without a known duration.

use core::ffi::{CStr, c_char, c_int};

use criterion::Criterion;
use obs_c_oracle::media_open_options::{
    oracle_mp_open_is_rtsp, oracle_mp_open_options, oracle_mp_seek_plan,
};
use obs_media_playback::ffi::open_options as rust;
use std::hint::black_box;

const INPUTS: [(&CStr, bool, c_int); 6] = [
    (c"/videos/clip.mp4", true, 2),
    (c"rtsp://127.0.0.1:554/cam", false, 0),
    (c"RTSPS://127.0.0.1:322/cam", false, 2),
    (c"rist://127.0.0.1:5000", false, 4),
    (c"srt://127.0.0.1:9000", false, 0),
    (c"http://127.0.0.1/stream.m3u8", false, 2),
];

/// `open-options.h` of one side.
struct Side {
    options: fn(*const c_char, bool, c_int) -> [bool; 4],
    is_rtsp: fn(*const c_char) -> bool,
    seek: fn(bool, bool) -> [bool; 2],
}

fn playlist(side: &Side) -> u32 {
    let mut sum = 0u32;
    for (path, local, buffering) in INPUTS {
        let path = black_box(path.as_ptr());
        for flag in (side.options)(path, local, buffering) {
            sum = sum.wrapping_mul(3).wrapping_add(u32::from(flag));
        }
        sum = sum
            .wrapping_mul(3)
            .wrapping_add(u32::from((side.is_rtsp)(path)));
        for has_duration in [false, true] {
            for flag in (side.seek)(black_box(has_duration), true) {
                sum = sum.wrapping_mul(3).wrapping_add(u32::from(flag));
            }
        }
    }
    sum
}

pub fn benchmarks(criterion: &mut Criterion) {
    let ported = Side {
        options: |p, l, b| {
            // SAFETY: p is one of the NUL-terminated INPUTS.
            let o = unsafe { rust::mp_open_options(p, l, b) };
            [o.buffer_size, o.no_buffer, o.live_probe, o.network]
        },
        // SAFETY: as above.
        is_rtsp: |p| unsafe { rust::mp_open_is_rtsp(p) },
        seek: |d, e| {
            let s = rust::mp_seek_plan(d, e);
            [s.backward, s.exact]
        },
    };
    let original = Side {
        options: |p, l, b| {
            // SAFETY: p is one of the NUL-terminated INPUTS.
            let o = unsafe { oracle_mp_open_options(p, l, b) };
            [o.buffer_size, o.no_buffer, o.live_probe, o.network]
        },
        // SAFETY: as above.
        is_rtsp: |p| unsafe { oracle_mp_open_is_rtsp(p) },
        seek: |d, e| {
            // SAFETY: plain values.
            let s = unsafe { oracle_mp_seek_plan(d, e) };
            [s.backward, s.exact]
        },
    };
    super::pair(
        criterion,
        "media_open_options/playlist",
        || playlist(&ported),
        || playlist(&original),
    );
}
