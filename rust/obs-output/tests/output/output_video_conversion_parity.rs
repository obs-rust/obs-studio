//! Tier 3: the Rust `obs_output_get_video_conversion()` shim against the
//! original extracted C, over a real `struct obs_output` fixture.
//!
//! Every case compares the returned pointer (the output's own
//! `video_conversion`, never a copy), every conversion field (the format,
//! colour space, range, width and height; the struct's padding is not part of
//! the contract), every byte outside them, and every warning's count, level
//! and exact text. Both sides read the same real video for its size and info,
//! so a scaled conversion also pins the `video_output_get_width()`,
//! `_height()` and `_info()` lookups.
//!
//! No input is excluded. No intentional differences (#2127 is the C's own
//! NULL for a scaled size without a video), and the mutant that skips the
//! video-info check is caught.

use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr;
use obs_media_io::ffi::video_io::{
    video_output_close, video_output_get_height, video_output_get_info, video_output_get_width,
    video_output_info, video_output_open,
};
use obs_output::ffi::get_video_conversion::obs_output_get_video_conversion;
use obs_output::video_checks::{OBS_OUTPUT_AUDIO, OBS_OUTPUT_ENCODED, OBS_OUTPUT_VIDEO};
use obs_output::video_conversion::{Host, get_video_conversion};
use obs_util::ffi::base::{base_get_log_handler, base_set_log_handler};
use proptest::prelude::*;

type Getter = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type GetLog = unsafe extern "C" fn(*mut *mut c_void, *mut *mut c_void);
type SetLog = unsafe extern "C" fn(*mut c_void, *mut c_void);

unsafe extern "C" {
    fn oracle_output_conversion_new(
        flags: u32,
        video: *mut c_void,
        set: bool,
        format: c_int,
        colorspace: c_int,
        range: c_int,
        width: u32,
        height: u32,
        scaled_width: u32,
        scaled_height: u32,
    ) -> *mut c_void;
    fn oracle_output_conversion_free(handle: *mut c_void);
    fn oracle_output_conversion_probe(
        handle: *mut c_void,
        getter: Getter,
        get_log: GetLog,
        set_log: SetLog,
        message: *mut c_char,
        message_size: usize,
    ) -> bool;
}

/// A uniquely owned real video, 64x48 NV12 as the C test's `obs_reset_video()`.
struct Video(*mut c_void);

impl Video {
    fn new() -> Self {
        let mut info = video_output_info {
            name: c"output-video-conversion".as_ptr(),
            format: 2,
            fps_num: 30,
            fps_den: 1,
            width: 64,
            height: 48,
            cache_size: 0,
            colorspace: 0,
            range: 0,
        };
        let mut video = core::ptr::null_mut();
        // SAFETY: output and info are writable; the name is static and
        // outlives the video.
        assert_eq!(unsafe { video_output_open(&mut video, &mut info) }, 0);
        Self(video)
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        // SAFETY: uniquely owned live video; close joins its worker before
        // freeing.
        unsafe { video_output_close(self.0) }
    }
}

struct Fixture(*mut c_void);

impl Drop for Fixture {
    fn drop(&mut self) {
        // SAFETY: uniquely owned fixture; it only borrows the video.
        unsafe { oracle_output_conversion_free(self.0) }
    }
}

/// Compare one case with `getter`; `None` means both sides agreed, else the
/// oracle's first difference.
fn compare(
    video: &Video,
    flags: u32,
    present: bool,
    set: bool,
    stored: (c_int, c_int, c_int, u32, u32),
    scaled: (u32, u32),
    getter: Getter,
) -> Option<String> {
    // SAFETY: the fixture is C-owned with the real private layout and borrows
    // the live video; it is freed by Fixture.
    let fixture = Fixture(unsafe {
        oracle_output_conversion_new(
            flags,
            if present {
                video.0
            } else {
                core::ptr::null_mut()
            },
            set,
            stored.0,
            stored.1,
            stored.2,
            stored.3,
            stored.4,
            scaled.0,
            scaled.1,
        )
    });
    assert!(!fixture.0.is_null(), "fixture allocation");
    let mut message = [0_i8; 512];
    // SAFETY: the fixture is live; the getter is the candidate and the log
    // accessors are real; the probe restores the previous handler and writes at
    // most the message buffer's length.
    let ok = unsafe {
        oracle_output_conversion_probe(
            fixture.0,
            getter,
            base_get_log_handler,
            base_set_log_handler,
            message.as_mut_ptr(),
            message.len(),
        )
    };
    if ok {
        return None;
    }
    // SAFETY: the probe NUL terminates the message it writes.
    Some(
        unsafe { CStr::from_ptr(message.as_ptr()) }
            .to_string_lossy()
            .into_owned(),
    )
}

/// Compare one case; on a mismatch the oracle's message says what differed.
fn probe(
    video: &Video,
    flags: u32,
    present: bool,
    set: bool,
    stored: (c_int, c_int, c_int, u32, u32),
    scaled: (u32, u32),
) {
    if let Some(text) = compare(
        video,
        flags,
        present,
        set,
        stored,
        scaled,
        obs_output_get_video_conversion,
    ) {
        panic!("{text:?}");
    }
}

const STORED: [(c_int, c_int, c_int, u32, u32); 4] = [
    (0, 0, 0, 0, 0),
    (1, 2, 2, 0, 0),
    (1, 2, 2, 16, 8),
    (15, -1, 7, u32::MAX, 1),
];

const SCALED: [(u32, u32); 9] = [
    (0, 0),
    (64, 48),
    (32, 24),
    (64, 24),
    (32, 0),
    (0, 24),
    (1, 1),
    (u32::MAX, 1),
    (u32::MAX, u32::MAX),
];

#[test]
fn characterized_cases_match_original_c() {
    if !super::isolated(concat!(
        module_path!(),
        "::characterized_cases_match_original_c"
    )) {
        return;
    }
    let video = Video::new();
    let flags = [
        OBS_OUTPUT_AUDIO | OBS_OUTPUT_VIDEO,
        OBS_OUTPUT_AUDIO,
        OBS_OUTPUT_VIDEO | OBS_OUTPUT_ENCODED,
        OBS_OUTPUT_ENCODED,
        u32::MAX,
    ];
    for flags in flags {
        for present in [false, true] {
            for set in [false, true] {
                for stored in STORED {
                    for scaled in SCALED {
                        probe(&video, flags, present, set, stored, scaled);
                    }
                }
            }
        }
    }
}

#[test]
fn random_cases_match_original_c() {
    if !super::isolated(concat!(module_path!(), "::random_cases_match_original_c")) {
        return;
    }
    let video = Video::new();
    let config = ProptestConfig {
        cases: obs_c_oracle::parity::cases(256),
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    let mut runner = proptest::test_runner::TestRunner::new(config);
    runner
        .run(
            &(
                any::<u32>(),
                any::<bool>(),
                any::<bool>(),
                any::<c_int>(),
                any::<c_int>(),
                any::<c_int>(),
                any::<u32>(),
                any::<u32>(),
                any::<u32>(),
                any::<u32>(),
            ),
            |(
                flags,
                present,
                set,
                format,
                colorspace,
                range,
                width,
                height,
                scaled_width,
                scaled_height,
            )| {
                probe(
                    &video,
                    flags,
                    present,
                    set,
                    (format, colorspace, range, width, height),
                    (scaled_width, scaled_height),
                );
                Ok(())
            },
        )
        .unwrap();
}

/// The name every implementation logs under.
const FUNCTION: &CStr = c"obs_output_get_video_conversion";

// The production adapter's entry points, for the mutant below.
unsafe extern "C" {
    fn obs_output_get_video_conversion_log_encoded(
        output: *const c_void,
        function: *const c_char,
    ) -> bool;
    fn obs_output_get_video_conversion_log_video(
        output: *const c_void,
        function: *const c_char,
    ) -> bool;
    fn obs_output_get_video_conversion_set(output: *const c_void) -> bool;
    fn obs_output_get_video_conversion_width(output: *const c_void) -> u32;
    fn obs_output_get_video_conversion_height(output: *const c_void) -> u32;
    fn obs_output_get_video_conversion_scaled_width(output: *const c_void) -> u32;
    fn obs_output_get_video_conversion_scaled_height(output: *const c_void) -> u32;
    fn obs_output_get_video_conversion_video(output: *const c_void) -> *mut c_void;
    fn obs_output_get_video_conversion_write_set(output: *mut c_void, width: u32, height: u32);
    fn obs_output_get_video_conversion_write_scaled(
        output: *mut c_void,
        format: c_int,
        colorspace: c_int,
        range: c_int,
        width: u32,
        height: u32,
    );
    fn obs_output_get_video_conversion_address(output: *mut c_void) -> *mut c_void;
}

/// The shim with one check skipped: a scaled plan without a video still writes
/// the default format and answers, where the original returns NULL (#2127).
struct UncheckedVideoInfo(*mut c_void);

impl Host for UncheckedVideoInfo {
    type Pointer = *mut c_void;

    fn log_flag_encoded(&mut self, function: &'static CStr) -> bool {
        // SAFETY: the probe keeps its fixture output live for the call; the
        // name is static and NUL terminated.
        unsafe { obs_output_get_video_conversion_log_encoded(self.0, function.as_ptr()) }
    }

    fn log_flag_video(&mut self, function: &'static CStr) -> bool {
        // SAFETY: as above.
        unsafe { obs_output_get_video_conversion_log_video(self.0, function.as_ptr()) }
    }

    fn set(&self) -> bool {
        // SAFETY: the probe keeps its fixture output readable.
        unsafe { obs_output_get_video_conversion_set(self.0) }
    }

    fn set_size(&self) -> (u32, u32) {
        // SAFETY: as above; these read fields only.
        unsafe {
            (
                obs_output_get_video_conversion_width(self.0),
                obs_output_get_video_conversion_height(self.0),
            )
        }
    }

    fn scaled_size(&self) -> (u32, u32) {
        // SAFETY: as above.
        unsafe {
            (
                obs_output_get_video_conversion_scaled_width(self.0),
                obs_output_get_video_conversion_scaled_height(self.0),
            )
        }
    }

    fn video_size(&self) -> (u32, u32) {
        // SAFETY: the borrowed video stays live for the call; both shims
        // accept NULL and answer 0.
        unsafe {
            let video = obs_output_get_video_conversion_video(self.0);
            (
                video_output_get_width(video),
                video_output_get_height(video),
            )
        }
    }

    fn video_format(&self) -> Option<c_int> {
        // SAFETY: as above; a live video's info is immutable for the call.
        unsafe {
            let info = video_output_get_info(obs_output_get_video_conversion_video(self.0));
            if info.is_null() {
                Some(0)
            } else {
                Some((*info).format)
            }
        }
    }

    fn write_set(&mut self, width: u32, height: u32) {
        // SAFETY: the probe keeps its fixture output writable.
        unsafe { obs_output_get_video_conversion_write_set(self.0, width, height) }
    }

    fn write_scaled(&mut self, format: i32, colorspace: i32, range: i32, width: u32, height: u32) {
        // SAFETY: as above; the fields are C's own.
        unsafe {
            obs_output_get_video_conversion_write_scaled(
                self.0, format, colorspace, range, width, height,
            )
        }
    }

    fn conversion(&mut self) -> *mut c_void {
        // SAFETY: as above; the address is the output's own field.
        unsafe { obs_output_get_video_conversion_address(self.0) }
    }
}

/// The mutant getter the probe runs beside the original C.
unsafe extern "C" fn skips_video_info_check(output: *mut c_void) -> *mut c_void {
    get_video_conversion(&mut UncheckedVideoInfo(output), FUNCTION).unwrap_or(ptr::null_mut())
}

/// One planted fault must make the parity probe fail: with a scaled size and
/// no video, the original C returns NULL and writes nothing, while skipping
/// the video-info check writes and answers.
#[test]
fn mutants_are_caught() {
    if !super::isolated(concat!(module_path!(), "::mutants_are_caught")) {
        return;
    }
    let video = Video::new();
    let stored = (0, 0, 0, 0, 0);
    let mutant = compare(
        &video,
        OBS_OUTPUT_VIDEO,
        false,
        false,
        stored,
        (32, 24),
        skips_video_info_check,
    );
    assert!(
        mutant.is_some(),
        "the skipped video-info check survived the parity probe"
    );
    // The same case passes with the real shim, so the check is the difference.
    probe(&video, OBS_OUTPUT_VIDEO, false, false, stored, (32, 24));
}
