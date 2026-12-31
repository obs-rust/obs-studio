//! Opens damaged media files through the hybrid media-playback (#7691): the
//! C in shared/media-playback with the Rust port in `obs-media-playback`
//! under it, and the host's FFmpeg.
//!
//! The first input byte picks the path (cached `full_decode` or streamed),
//! the duration measurement, preload, a seek, looping and the speed; the rest
//! is the file. Each run plays at most 12 video frames or 1.5 s, asks for the
//! duration, frame count and time, stops and frees. Anything ASan or a hang
//! (-timeout) reports is a finding. FFmpeg itself is not instrumented.
//! Seeds: `uv run rust/obs-media-playback/fuzz/seeds.py <dir>`.

#![no_main]

use libfuzzer_sys::fuzz_target;
use std::ffi::{CString, c_char, c_int, c_uint};
use std::io::Write;

use obs_media_playback as _; // the Rust half the C calls into

/// The hash of the C archive build.rs links: makes a C change a change of
/// this crate for a compiler cache.
#[used]
static C_ARCHIVE: &str = env!("OBS_MEDIA_PLAYBACK_FUZZ_C");

unsafe extern "C" {
    fn mp_fuzz_open(path: *const c_char, mode: c_uint) -> c_int;
}

fuzz_target!(|input: &[u8]| {
    let Some((&mode, file)) = input.split_first() else {
        return;
    };
    // One file per process, rewritten for every input.
    let path = std::env::temp_dir().join(format!("obs-media-open-{}.bin", std::process::id()));
    {
        let mut out = std::fs::File::create(&path).expect("temporary file");
        out.write_all(file).expect("temporary file");
    }
    let c_path = CString::new(path.to_str().expect("UTF-8 temp dir")).unwrap();
    // SAFETY: c_path is a NUL-terminated path that outlives the call, which
    // opens, plays and frees the media before it returns.
    let result = unsafe { mp_fuzz_open(c_path.as_ptr(), c_uint::from(mode)) };
    assert!(result >= 0, "os_event_init failed");
});
