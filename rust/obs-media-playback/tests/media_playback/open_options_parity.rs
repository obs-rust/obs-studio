//! Tier 3: the Rust `mp_open_options`, `mp_open_is_rtsp` and `mp_seek_plan`
//! against the original C (`open-options.c.h`, built as
//! `obs_c_oracle::media_open_options`), over every combination of the
//! arguments and paths at the edges of each prefix.

use core::ffi::{CStr, c_char, c_int};
use core::mem::{offset_of, size_of};
use core::ptr;

use obs_c_oracle::media_open_options::{
    OPEN_OPTIONS_LAYOUT_LEN, OracleOpenOptions, OracleSeekPlan, oracle_mp_open_is_rtsp,
    oracle_mp_open_options, oracle_mp_open_options_layout, oracle_mp_seek_plan,
};
use obs_media_playback::ffi::open_options as rust;
use obs_media_playback::open_options::{OpenOptions, SeekPlan};

const PATHS: [&CStr; 22] = [
    c"",
    c"/videos/clip.mp4",
    c"C:\\videos\\clip.mkv",
    c"rist",
    c"ris",
    c"rist://127.0.0.1:5000",
    c"RIST://127.0.0.1:5000",
    c"ristretto.mp4",
    c"rtsp://127.0.0.1:554/cam",
    c"RTSP://127.0.0.1:554/cam",
    c"rtsps://127.0.0.1:322/cam",
    c"RtSpS://127.0.0.1:322/cam",
    c"rtsp://",
    c"rtsp:/",
    c"rtsps:/",
    c"rtsps",
    c" rtsp://127.0.0.1",
    c"rtmp://127.0.0.1/live",
    c"srt://127.0.0.1:9000",
    c"http://127.0.0.1/stream.m3u8",
    // Non-ASCII bytes: the C's tolower() leaves them as they are.
    c"\xd2tsp://127.0.0.1",
    c"rts\xf0://127.0.0.1",
];

const BUFFERING: [c_int; 6] = [0, 1, 2, -1, c_int::MAX, c_int::MIN];

fn pointers() -> impl Iterator<Item = *const c_char> {
    PATHS
        .iter()
        .map(|p| p.as_ptr())
        .chain(core::iter::once(ptr::null()))
}

const fn oracle_options(o: OpenOptions) -> OracleOpenOptions {
    OracleOpenOptions {
        buffer_size: o.buffer_size,
        no_buffer: o.no_buffer,
        live_probe: o.live_probe,
        network: o.network,
    }
}

const fn oracle_plan(p: SeekPlan) -> OracleSeekPlan {
    OracleSeekPlan {
        backward: p.backward,
        exact: p.exact,
    }
}

#[test]
fn the_structs_have_the_c_layout() {
    let mut c = [0usize; OPEN_OPTIONS_LAYOUT_LEN];
    // SAFETY: writes OPEN_OPTIONS_LAYOUT_LEN values.
    unsafe { oracle_mp_open_options_layout(&raw mut c) };
    let ours = [
        size_of::<OpenOptions>(),
        offset_of!(OpenOptions, buffer_size),
        offset_of!(OpenOptions, no_buffer),
        offset_of!(OpenOptions, live_probe),
        offset_of!(OpenOptions, network),
        size_of::<SeekPlan>(),
        offset_of!(SeekPlan, backward),
        offset_of!(SeekPlan, exact),
    ];
    assert_eq!(ours, c);
}

#[test]
fn the_open_options_match_the_c() {
    for path in pointers() {
        for is_local_file in [false, true] {
            for buffering in BUFFERING {
                // SAFETY: path is NULL or one of the NUL-terminated PATHS.
                let ours = unsafe { rust::mp_open_options(path, is_local_file, buffering) };
                // SAFETY: as above.
                let theirs = unsafe { oracle_mp_open_options(path, is_local_file, buffering) };
                assert_eq!(
                    oracle_options(ours),
                    theirs,
                    "{path:?} local {is_local_file} buffering {buffering}"
                );
            }
        }
    }
}

#[test]
fn the_rtsp_check_matches_the_c() {
    for path in pointers() {
        // SAFETY: path is NULL or one of the NUL-terminated PATHS.
        let ours = unsafe { rust::mp_open_is_rtsp(path) };
        // SAFETY: as above.
        let theirs = unsafe { oracle_mp_open_is_rtsp(path) };
        assert_eq!(ours, theirs, "{path:?}");
    }
}

#[test]
fn the_seek_plan_matches_the_c() {
    for has_duration in [false, true] {
        for exact in [false, true] {
            let ours = rust::mp_seek_plan(has_duration, exact);
            // SAFETY: plain values.
            let theirs = unsafe { oracle_mp_seek_plan(has_duration, exact) };
            assert_eq!(
                oracle_plan(ours),
                theirs,
                "duration {has_duration} exact {exact}"
            );
        }
    }
}
