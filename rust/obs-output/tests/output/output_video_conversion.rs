//! Tier 1 mirrors `test/cmocka/test_output_input_checks.c`'s
//! `conversion_with_video`, `conversion_no_video_unscaled`,
//! `conversion_no_video_scaled` and `conversion_no_video_set` over a model
//! output, plus the pointer identity, the no-write plans and the two gate
//! warnings that test cannot see.
//!
//! The model is a real field, not a value returned by copy: `Host::conversion`
//! hands back the address of the fixture's own `video_conversion`, so every
//! success is checked against that same address.

use obs_output::video_checks::{OBS_OUTPUT_AUDIO, OBS_OUTPUT_ENCODED, OBS_OUTPUT_VIDEO};
use obs_output::video_conversion::{
    self as conversion, Host, VIDEO_CS_DEFAULT, VIDEO_RANGE_DEFAULT,
};

const VIDEO_WIDTH: u32 = 64;
const VIDEO_HEIGHT: u32 = 48;
const I420: i32 = 1;
const NV12: i32 = 2;
const CS_601: i32 = 2;
const RANGE_FULL: i32 = 2;

const FUNCTION: &core::ffi::CStr = c"obs_output_get_video_conversion";

/// `struct video_scale_info`, in its C field order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ScaleInfo {
    format: i32,
    width: u32,
    height: u32,
    range: i32,
    colorspace: i32,
}

/// One write the core asked the host for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Write {
    Set {
        width: u32,
        height: u32,
    },
    Scaled {
        format: i32,
        colorspace: i32,
        range: i32,
        width: u32,
        height: u32,
    },
}

/// One warning the gate asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Log {
    Encoded,
    Video,
}

/// A model output: the flags, the stored conversion, the scaled size, an
/// optional video (its size and format) and the effects of a call.
struct Model {
    flags: u32,
    set: bool,
    conversion: ScaleInfo,
    scaled: (u32, u32),
    video: Option<(u32, u32, i32)>,
    logs: Vec<Log>,
    writes: Vec<Write>,
}

impl Model {
    fn new(
        flags: u32,
        set: bool,
        conversion: ScaleInfo,
        scaled: (u32, u32),
        video: Option<(u32, u32, i32)>,
    ) -> Self {
        Self {
            flags,
            set,
            conversion,
            scaled,
            video,
            logs: Vec::new(),
            writes: Vec::new(),
        }
    }

    /// A raw output with a 64x48 NV12 video, as `create_output()` makes.
    fn with_video() -> Self {
        Self::new(
            OBS_OUTPUT_AUDIO | OBS_OUTPUT_VIDEO,
            false,
            ScaleInfo::default(),
            (0, 0),
            Some((VIDEO_WIDTH, VIDEO_HEIGHT, NV12)),
        )
    }

    /// The same output after `obs_output_set_media(output, NULL, ...)`.
    fn without_video() -> Self {
        Self::new(
            OBS_OUTPUT_AUDIO | OBS_OUTPUT_VIDEO,
            false,
            ScaleInfo::default(),
            (0, 0),
            None,
        )
    }

    fn store(&mut self, conversion: ScaleInfo) {
        self.set = true;
        self.conversion = conversion;
    }

    fn scaled(&mut self, width: u32, height: u32) {
        self.scaled = (width, height);
    }

    fn call(&mut self) -> Option<*const ScaleInfo> {
        conversion::get_video_conversion(self, FUNCTION)
    }

    /// The address of the fixture's own field, never a copy.
    fn address(&self) -> *const ScaleInfo {
        &self.conversion
    }
}

impl Host for Model {
    type Pointer = *const ScaleInfo;

    fn log_flag_encoded(&mut self, function: &'static core::ffi::CStr) -> bool {
        assert_eq!(function, FUNCTION);
        if self.flags & OBS_OUTPUT_ENCODED != 0 {
            self.logs.push(Log::Encoded);
            true
        } else {
            false
        }
    }

    fn log_flag_video(&mut self, function: &'static core::ffi::CStr) -> bool {
        assert_eq!(function, FUNCTION);
        if self.flags & OBS_OUTPUT_VIDEO == 0 {
            self.logs.push(Log::Video);
            false
        } else {
            true
        }
    }

    fn set(&self) -> bool {
        self.set
    }

    fn set_size(&self) -> (u32, u32) {
        (self.conversion.width, self.conversion.height)
    }

    fn scaled_size(&self) -> (u32, u32) {
        self.scaled
    }

    fn video_size(&self) -> (u32, u32) {
        self.video
            .map(|(width, height, _)| (width, height))
            .unwrap_or((0, 0))
    }

    fn video_format(&self) -> Option<i32> {
        self.video.map(|(_, _, format)| format)
    }

    fn write_set(&mut self, width: u32, height: u32) {
        self.writes.push(Write::Set { width, height });
        self.conversion.width = width;
        self.conversion.height = height;
    }

    fn write_scaled(&mut self, format: i32, colorspace: i32, range: i32, width: u32, height: u32) {
        self.writes.push(Write::Scaled {
            format,
            colorspace,
            range,
            width,
            height,
        });
        self.conversion = ScaleInfo {
            format,
            width,
            height,
            range,
            colorspace,
        };
    }

    fn conversion(&mut self) -> *const ScaleInfo {
        &self.conversion
    }
}

/// The C test's `check_conversion()`: the pointer is this output's field and
/// every field has the expected value.
fn check_conversion(model: &mut Model, expected: ScaleInfo, what: &str) {
    let address = model.address();
    let got = model
        .call()
        .unwrap_or_else(|| panic!("{what}: no conversion"));
    assert_eq!(
        got, address,
        "{what}: not the output's own video_conversion"
    );
    assert_eq!(model.conversion, expected, "{what}");
    assert_eq!(got, model.address(), "{what}: a later call moves it");
}

/// The C test's `check_no_conversion()`.
fn check_no_conversion(model: &mut Model, what: &str) {
    let before = model.conversion;
    assert_eq!(model.call(), None, "{what}: conversion");
    assert_eq!(model.conversion, before, "{what}: wrote without a plan");
    assert!(model.writes.is_empty(), "{what}: wrote");
    assert!(model.logs.is_empty(), "{what}: warned on a valid call");
}

/// `conversion_with_video`: the video is 64x48 NV12; a scaled size equal to it
/// or absent is none, another is the scaled conversion, and a set conversion
/// fills only its missing axes.
#[test]
fn conversion_with_video_matches_test_output_input_checks() {
    let mut model = Model::with_video();
    check_no_conversion(&mut model, "video, no scaled size");

    model.scaled(VIDEO_WIDTH, VIDEO_HEIGHT);
    check_no_conversion(&mut model, "video, scaled to the video size");

    model.scaled(32, 24);
    check_conversion(
        &mut model,
        ScaleInfo {
            format: NV12,
            width: 32,
            height: 24,
            range: VIDEO_RANGE_DEFAULT,
            colorspace: VIDEO_CS_DEFAULT,
        },
        "video, scaled to 32x24",
    );

    model.scaled(VIDEO_WIDTH, 24);
    check_conversion(
        &mut model,
        ScaleInfo {
            format: NV12,
            width: VIDEO_WIDTH,
            height: 24,
            range: VIDEO_RANGE_DEFAULT,
            colorspace: VIDEO_CS_DEFAULT,
        },
        "video, scaled height only",
    );

    let mut model = Model::with_video();
    model.store(ScaleInfo {
        format: I420,
        colorspace: CS_601,
        range: RANGE_FULL,
        ..ScaleInfo::default()
    });
    check_conversion(
        &mut model,
        ScaleInfo {
            format: I420,
            width: VIDEO_WIDTH,
            height: VIDEO_HEIGHT,
            range: RANGE_FULL,
            colorspace: CS_601,
        },
        "video, set conversion of 0x0",
    );

    let mut model = Model::with_video();
    model.scaled(32, 24);
    model.store(ScaleInfo {
        format: I420,
        colorspace: CS_601,
        range: RANGE_FULL,
        ..ScaleInfo::default()
    });
    check_conversion(
        &mut model,
        ScaleInfo {
            format: I420,
            width: 32,
            height: 24,
            range: RANGE_FULL,
            colorspace: CS_601,
        },
        "video, scaled, set conversion of 0x0",
    );

    let mut model = Model::with_video();
    model.scaled(32, 24);
    model.store(ScaleInfo {
        format: I420,
        colorspace: CS_601,
        range: RANGE_FULL,
        width: 16,
        height: 8,
    });
    check_conversion(
        &mut model,
        ScaleInfo {
            format: I420,
            width: 16,
            height: 8,
            range: RANGE_FULL,
            colorspace: CS_601,
        },
        "video, scaled, set conversion of 16x8",
    );
}

/// `conversion_no_video_unscaled`: no video and no scaled size is none.
#[test]
fn conversion_no_video_unscaled_matches_test_output_input_checks() {
    let mut model = Model::without_video();
    check_no_conversion(&mut model, "no video, no scaled size");
}

/// `conversion_no_video_scaled`: a scaled size with no video has nothing to
/// convert from, so it returns NULL and writes nothing (#2127).
#[test]
fn conversion_no_video_scaled_matches_test_output_input_checks() {
    let mut model = Model::without_video();
    model.scaled(32, 24);
    check_no_conversion(&mut model, "no video, scaled to 32x24");
}

/// `conversion_no_video_set`: a set conversion never needs the video's info;
/// only its missing axes are filled from the scaled size (or 0).
#[test]
fn conversion_no_video_set_matches_test_output_input_checks() {
    let set = ScaleInfo {
        format: I420,
        colorspace: CS_601,
        range: RANGE_FULL,
        ..ScaleInfo::default()
    };

    let mut model = Model::without_video();
    model.store(set);
    check_conversion(
        &mut model,
        ScaleInfo {
            width: 0,
            height: 0,
            ..set
        },
        "no video, set conversion of 0x0",
    );

    let mut model = Model::without_video();
    model.scaled(32, 24);
    model.store(set);
    check_conversion(
        &mut model,
        ScaleInfo {
            width: 32,
            height: 24,
            ..set
        },
        "no video, scaled to 32x24, set conversion of 0x0",
    );

    let mut model = Model::without_video();
    model.scaled(32, 24);
    model.store(ScaleInfo {
        width: 16,
        height: 8,
        ..set
    });
    check_conversion(
        &mut model,
        ScaleInfo {
            width: 16,
            height: 8,
            ..set
        },
        "no video, scaled to 32x24, set conversion of 16x8",
    );
}

/// The answer is the output's own `video_conversion`: its address does not
/// move between calls and the values are read back through it.
#[test]
fn returned_pointer_is_the_outputs_own_field() {
    let mut model = Model::with_video();
    model.scaled(32, 24);
    let address = model.address();
    let first = model.call().expect("scaled conversion");
    assert_eq!(first, address);
    assert_eq!(model.conversion.width, 32, "read back through the field");
    let second = model.call().expect("scaled conversion");
    assert_eq!(second, address);
    assert_eq!(second, first);
    assert_eq!(model.writes.len(), 2, "one write per call");
}

/// A plan of none and a scaled plan without video write nothing: the stored
/// conversion, including the format, colours and range, is untouched.
#[test]
fn other_plans_write_nothing() {
    let stored = ScaleInfo {
        format: I420,
        colorspace: CS_601,
        range: RANGE_FULL,
        width: 7,
        height: 9,
    };

    let mut model = Model::new(
        OBS_OUTPUT_VIDEO,
        false,
        stored,
        (VIDEO_WIDTH, VIDEO_HEIGHT),
        Some((VIDEO_WIDTH, VIDEO_HEIGHT, NV12)),
    );
    assert_eq!(model.call(), None, "scaled to the video size");
    assert_eq!(model.conversion, stored);
    assert!(model.writes.is_empty());

    let mut model = Model::new(OBS_OUTPUT_VIDEO, false, stored, (32, 24), None);
    assert_eq!(model.call(), None, "scaled without a video");
    assert_eq!(model.conversion, stored);
    assert!(model.writes.is_empty());
}

/// The gate: `log_flag_encoded(..., true) || !log_flag_video(...)`. An encoded
/// output warns once and never asks the video flag; a non-video output warns
/// once; a valid raw video output warns not at all.
#[test]
fn gate_warns_once_and_writes_nothing() {
    let mut encoded = Model::new(
        OBS_OUTPUT_VIDEO | OBS_OUTPUT_ENCODED,
        false,
        ScaleInfo::default(),
        (0, 0),
        Some((VIDEO_WIDTH, VIDEO_HEIGHT, NV12)),
    );
    assert_eq!(encoded.call(), None);
    assert_eq!(encoded.logs, [Log::Encoded]);

    let mut non_video = Model::new(OBS_OUTPUT_AUDIO, false, ScaleInfo::default(), (0, 0), None);
    assert_eq!(non_video.call(), None);
    assert_eq!(non_video.logs, [Log::Video]);

    let mut both = Model::new(
        OBS_OUTPUT_ENCODED,
        false,
        ScaleInfo::default(),
        (0, 0),
        None,
    );
    assert_eq!(both.call(), None);
    assert_eq!(both.logs, [Log::Encoded], "no video warning after encoded");

    for model in [&mut encoded, &mut non_video, &mut both] {
        assert!(model.writes.is_empty());
        assert_eq!(model.conversion, ScaleInfo::default());
    }

    let mut valid = Model::with_video();
    assert_eq!(valid.call(), None);
    assert!(valid.logs.is_empty());
}
