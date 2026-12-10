//! Tier 1: the safe core of `libobs/obs-video-gpu-conversion.c.h` (#6462).
//!
//! A recording [`Host`] poses as the mix's fields and the graphics device: it
//! logs every field write, log line and graphics call in order, and each
//! creation answers from the test's script. That pins the C's control flow
//! where it is easy to get wrong: the no-conversion path's three log lines,
//! the encode pair created before the planes and its failure with no cleanup,
//! the plane loop that keeps going after a failure and then tears down both
//! convert arrays whole, the `GS_UNKNOWN` skip, and the render and output
//! textures that are still created after the slot loop failed.

use core::cell::{Cell, RefCell};
use core::ffi::CStr;

use obs_core::video_gpu_conversion::{self, EncodeKind, Host, Log};
use obs_core::video_plan::{GsColorFormat, GsColorSpace, OutputPlan, VideoPlane};
use obs_media_io::video_io::VideoFormat;

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;
const BASE_WIDTH: u32 = 2560;
const BASE_HEIGHT: u32 = 1440;

const Y: VideoPlane = VideoPlane {
    width: WIDTH,
    height: HEIGHT,
    format: GsColorFormat::R8,
};
const UV: VideoPlane = VideoPlane {
    width: WIDTH / 2,
    height: HEIGHT / 2,
    format: GsColorFormat::R8g8,
};
const NONE: VideoPlane = VideoPlane::NONE;

/// One call the core made, in order.
#[derive(Debug, Clone, PartialEq)]
enum Call {
    SetConversion {
        needed: bool,
        techs: [Option<&'static CStr>; 3],
        width_i: f32,
        height_i: f32,
    },
    SetNv12(bool),
    SetP010(bool),
    SetGpuConversion(bool),
    SetRenderSpace(GsColorSpace),
    Log(Log),
    ClearConvert,
    EncodePair(EncodeKind, u32, u32),
    Convert(usize, u32, u32, GsColorFormat),
    DestroyConvertAll,
    InitEncodeCopy(usize),
    Copy(usize, usize, u32, u32, GsColorFormat),
    DestroyCopyAll,
    Render(u32, u32, GsColorFormat),
    Output(u32, u32, GsColorFormat),
    DestroyRenderAndOutput,
}

/// Which creations the fake device refuses.
#[derive(Debug, Default)]
struct Fail {
    encode_pair: bool,
    convert: Vec<usize>,
    encode_copy: Vec<usize>,
    copy: Vec<(usize, usize)>,
    render: bool,
    output: bool,
}

/// The mix's fields and the device.
struct Model {
    format: VideoFormat,
    plan: OutputPlan,
    nv12_available: bool,
    p010_available: bool,
    gpu_conversion: Cell<bool>,
    fail: Fail,
    calls: RefCell<Vec<Call>>,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            format: VideoFormat::Nv12,
            plan: plan(true, [Y, UV, NONE]),
            nv12_available: true,
            p010_available: false,
            gpu_conversion: Cell::new(true),
            fail: Fail::default(),
            calls: RefCell::new(Vec::new()),
        }
    }
}

impl Model {
    fn calls(&self) -> Vec<Call> {
        self.calls.borrow().clone()
    }

    fn push(&self, call: Call) {
        self.calls.borrow_mut().push(call);
    }
}

fn plan(conversion_needed: bool, planes: [VideoPlane; 3]) -> OutputPlan {
    OutputPlan {
        conversion_needed,
        conversion_techs: [Some(c"ConversionY"), Some(c"ConversionUV"), None],
        conversion_width_i: 1.0 / WIDTH as f32,
        conversion_height_i: 1.0 / HEIGHT as f32,
        planes,
        texture_format: GsColorFormat::Rgba,
        render_space: GsColorSpace::Cs709Scrgb,
    }
}

impl Host for Model {
    fn width(&self) -> u32 {
        WIDTH
    }

    fn height(&self) -> u32 {
        HEIGHT
    }

    fn base_width(&self) -> u32 {
        BASE_WIDTH
    }

    fn base_height(&self) -> u32 {
        BASE_HEIGHT
    }

    fn format(&self) -> VideoFormat {
        self.format
    }

    fn format_value(&self) -> u32 {
        self.format as u32
    }

    fn plan(&self) -> OutputPlan {
        self.plan
    }

    fn nv12_available(&self) -> bool {
        self.nv12_available
    }

    fn p010_available(&self) -> bool {
        self.p010_available
    }

    fn set_conversion(
        &self,
        needed: bool,
        techs: [Option<&'static CStr>; 3],
        width_i: f32,
        height_i: f32,
    ) {
        self.push(Call::SetConversion {
            needed,
            techs,
            width_i,
            height_i,
        });
    }

    fn set_nv12_tex(&self, on: bool) {
        self.push(Call::SetNv12(on));
    }

    fn set_p010_tex(&self, on: bool) {
        self.push(Call::SetP010(on));
    }

    fn set_gpu_conversion(&self, on: bool) {
        self.gpu_conversion.set(on);
        self.push(Call::SetGpuConversion(on));
    }

    fn gpu_conversion(&self) -> bool {
        self.gpu_conversion.get()
    }

    fn set_render_space(&self, space: GsColorSpace) {
        self.push(Call::SetRenderSpace(space));
    }

    fn log(&self, line: Log) {
        self.push(Call::Log(line));
    }

    fn clear_convert_slots(&self) {
        self.push(Call::ClearConvert);
    }

    fn create_encode_pair(&self, kind: EncodeKind, width: u32, height: u32) -> bool {
        self.push(Call::EncodePair(kind, width, height));
        !self.fail.encode_pair
    }

    fn create_convert_texture(
        &self,
        channel: usize,
        width: u32,
        height: u32,
        format: GsColorFormat,
    ) -> bool {
        self.push(Call::Convert(channel, width, height, format));
        !self.fail.convert.contains(&channel)
    }

    fn destroy_all_convert_textures(&self) {
        self.push(Call::DestroyConvertAll);
    }

    fn init_encode_copy_surface(&self, _width: u32, _height: u32, i: usize) -> bool {
        self.push(Call::InitEncodeCopy(i));
        !self.fail.encode_copy.contains(&i)
    }

    fn create_copy_surface(
        &self,
        i: usize,
        channel: usize,
        width: u32,
        height: u32,
        format: GsColorFormat,
    ) -> bool {
        self.push(Call::Copy(i, channel, width, height, format));
        !self.fail.copy.contains(&(i, channel))
    }

    fn destroy_all_copy_surfaces(&self) {
        self.push(Call::DestroyCopyAll);
    }

    fn create_render_texture(&self, width: u32, height: u32, format: GsColorFormat) -> bool {
        self.push(Call::Render(width, height, format));
        !self.fail.render
    }

    fn create_output_texture(&self, width: u32, height: u32, format: GsColorFormat) -> bool {
        self.push(Call::Output(width, height, format));
        !self.fail.output
    }

    fn destroy_render_and_output(&self) {
        self.push(Call::DestroyRenderAndOutput);
    }
}

fn set_conversion() -> Call {
    Call::SetConversion {
        needed: true,
        techs: [Some(c"ConversionY"), Some(c"ConversionUV"), None],
        width_i: 1.0 / WIDTH as f32,
        height_i: 1.0 / HEIGHT as f32,
    }
}

#[test]
fn no_conversion_logs_the_format_and_stops_before_any_texture() {
    let model = Model {
        plan: plan(false, [NONE, NONE, NONE]),
        ..Model::default()
    };

    assert!(video_gpu_conversion::init_gpu_conversion(&model));
    assert_eq!(
        model.calls(),
        [
            Call::SetConversion {
                needed: false,
                techs: [Some(c"ConversionY"), Some(c"ConversionUV"), None],
                width_i: 1.0 / WIDTH as f32,
                height_i: 1.0 / HEIGHT as f32,
            },
            Call::SetNv12(true),
            Call::SetP010(false),
            Call::Log(Log::GpuFormatUnavailable(2)),
            Call::SetGpuConversion(false),
            Call::SetNv12(false),
            Call::SetP010(false),
            Call::Log(Log::Nv12Unavailable),
        ]
    );
}

#[test]
fn nv12_creates_the_encode_pair_then_every_plane() {
    let model = Model::default();

    assert!(video_gpu_conversion::init_gpu_conversion(&model));
    assert_eq!(
        model.calls(),
        [
            set_conversion(),
            Call::SetNv12(true),
            Call::SetP010(false),
            Call::Log(Log::Nv12Enabled),
            Call::Log(Log::P010Unavailable),
            Call::ClearConvert,
            Call::EncodePair(EncodeKind::Nv12, WIDTH, HEIGHT),
            Call::Convert(0, WIDTH, HEIGHT, GsColorFormat::R8),
            Call::Convert(1, WIDTH / 2, HEIGHT / 2, GsColorFormat::R8g8),
        ]
    );
}

#[test]
fn p010_creates_the_p010_pair() {
    let model = Model {
        format: VideoFormat::P010,
        p010_available: true,
        ..Model::default()
    };

    assert!(video_gpu_conversion::init_gpu_conversion(&model));
    assert_eq!(
        model.calls(),
        [
            set_conversion(),
            Call::SetNv12(false),
            Call::SetP010(true),
            Call::Log(Log::Nv12Unavailable),
            Call::Log(Log::P010Enabled),
            Call::ClearConvert,
            Call::EncodePair(EncodeKind::P010, WIDTH, HEIGHT),
            Call::Convert(0, WIDTH, HEIGHT, GsColorFormat::R8),
            Call::Convert(1, WIDTH / 2, HEIGHT / 2, GsColorFormat::R8g8),
        ]
    );
}

#[test]
fn an_nv12_format_without_support_creates_no_pair() {
    let model = Model {
        nv12_available: false,
        ..Model::default()
    };

    assert!(video_gpu_conversion::init_gpu_conversion(&model));
    assert_eq!(
        model.calls(),
        [
            set_conversion(),
            Call::SetNv12(false),
            Call::SetP010(false),
            Call::Log(Log::Nv12Unavailable),
            Call::Log(Log::P010Unavailable),
            Call::ClearConvert,
            Call::Convert(0, WIDTH, HEIGHT, GsColorFormat::R8),
            Call::Convert(1, WIDTH / 2, HEIGHT / 2, GsColorFormat::R8g8),
        ]
    );
}

#[test]
fn an_encode_pair_failure_returns_without_cleanup() {
    let model = Model {
        fail: Fail {
            encode_pair: true,
            ..Fail::default()
        },
        ..Model::default()
    };

    assert!(!video_gpu_conversion::init_gpu_conversion(&model));
    assert_eq!(
        model.calls().last(),
        Some(&Call::EncodePair(EncodeKind::Nv12, WIDTH, HEIGHT))
    );
    assert!(!model.calls().contains(&Call::DestroyConvertAll));
}

#[test]
fn a_failed_plane_still_creates_the_rest_then_cleans_up_whole() {
    let model = Model {
        fail: Fail {
            convert: vec![1],
            ..Fail::default()
        },
        ..Model::default()
    };

    assert!(!video_gpu_conversion::init_gpu_conversion(&model));
    assert_eq!(
        model.calls(),
        [
            set_conversion(),
            Call::SetNv12(true),
            Call::SetP010(false),
            Call::Log(Log::Nv12Enabled),
            Call::Log(Log::P010Unavailable),
            Call::ClearConvert,
            Call::EncodePair(EncodeKind::Nv12, WIDTH, HEIGHT),
            Call::Convert(0, WIDTH, HEIGHT, GsColorFormat::R8),
            Call::Convert(1, WIDTH / 2, HEIGHT / 2, GsColorFormat::R8g8),
            Call::DestroyConvertAll,
        ]
    );
}

#[test]
fn an_unknown_plane_is_skipped() {
    let model = Model {
        plan: plan(true, [NONE, UV, NONE]),
        ..Model::default()
    };

    assert!(video_gpu_conversion::init_gpu_conversion(&model));
    let created: Vec<_> = model
        .calls()
        .into_iter()
        .filter(|call| matches!(call, Call::Convert(..)))
        .collect();
    assert_eq!(
        created,
        [Call::Convert(1, WIDTH / 2, HEIGHT / 2, GsColorFormat::R8g8)]
    );
}

#[test]
fn copy_surfaces_stop_at_the_first_failure() {
    let model = Model {
        plan: plan(true, [Y, UV, Y]),
        fail: Fail {
            copy: vec![(0, 1)],
            ..Fail::default()
        },
        ..Model::default()
    };

    assert!(!video_gpu_conversion::init_gpu_copy_surfaces(&model, 0));
    assert_eq!(
        model.calls(),
        [
            Call::Copy(0, 0, WIDTH, HEIGHT, GsColorFormat::R8),
            Call::Copy(0, 1, WIDTH / 2, HEIGHT / 2, GsColorFormat::R8g8),
        ]
    );
}

#[test]
fn copy_surfaces_create_every_plane_of_the_slot() {
    let model = Model::default();

    assert!(video_gpu_conversion::init_gpu_copy_surfaces(&model, 1));
    assert_eq!(
        model.calls(),
        [
            Call::Copy(1, 0, WIDTH, HEIGHT, GsColorFormat::R8),
            Call::Copy(1, 1, WIDTH / 2, HEIGHT / 2, GsColorFormat::R8g8),
        ]
    );
}

#[test]
fn textures_with_gpu_conversion_copy_every_plane_of_both_slots() {
    let model = Model::default();

    assert!(video_gpu_conversion::init_textures(&model));
    assert_eq!(
        model.calls(),
        [
            Call::InitEncodeCopy(0),
            Call::Copy(0, 0, WIDTH, HEIGHT, GsColorFormat::R8),
            Call::Copy(0, 1, WIDTH / 2, HEIGHT / 2, GsColorFormat::R8g8),
            Call::InitEncodeCopy(1),
            Call::Copy(1, 0, WIDTH, HEIGHT, GsColorFormat::R8),
            Call::Copy(1, 1, WIDTH / 2, HEIGHT / 2, GsColorFormat::R8g8),
            Call::Render(BASE_WIDTH, BASE_HEIGHT, GsColorFormat::Rgba),
            Call::Output(WIDTH, HEIGHT, GsColorFormat::Rgba),
            Call::SetRenderSpace(GsColorSpace::Cs709Scrgb),
        ]
    );
}

#[test]
fn textures_without_gpu_conversion_make_one_surface_per_slot() {
    let model = Model {
        gpu_conversion: Cell::new(false),
        ..Model::default()
    };

    assert!(video_gpu_conversion::init_textures(&model));
    assert_eq!(
        model.calls(),
        [
            Call::InitEncodeCopy(0),
            Call::Copy(0, 0, WIDTH, HEIGHT, GsColorFormat::Rgba),
            Call::InitEncodeCopy(1),
            Call::Copy(1, 0, WIDTH, HEIGHT, GsColorFormat::Rgba),
            Call::Render(BASE_WIDTH, BASE_HEIGHT, GsColorFormat::Rgba),
            Call::Output(WIDTH, HEIGHT, GsColorFormat::Rgba),
            Call::SetRenderSpace(GsColorSpace::Cs709Scrgb),
        ]
    );
}

#[test]
fn a_failed_slot_still_makes_the_textures_then_cleans_up() {
    let model = Model {
        fail: Fail {
            encode_copy: vec![1],
            ..Fail::default()
        },
        ..Model::default()
    };

    assert!(!video_gpu_conversion::init_textures(&model));
    assert_eq!(
        model.calls(),
        [
            Call::InitEncodeCopy(0),
            Call::Copy(0, 0, WIDTH, HEIGHT, GsColorFormat::R8),
            Call::Copy(0, 1, WIDTH / 2, HEIGHT / 2, GsColorFormat::R8g8),
            Call::InitEncodeCopy(1),
            Call::Render(BASE_WIDTH, BASE_HEIGHT, GsColorFormat::Rgba),
            Call::Output(WIDTH, HEIGHT, GsColorFormat::Rgba),
            Call::DestroyCopyAll,
            Call::DestroyRenderAndOutput,
        ]
    );
}

#[test]
fn a_failed_render_texture_keeps_the_output_and_cleans_up() {
    let model = Model {
        fail: Fail {
            render: true,
            ..Fail::default()
        },
        ..Model::default()
    };

    assert!(!video_gpu_conversion::init_textures(&model));
    assert_eq!(
        model.calls(),
        [
            Call::InitEncodeCopy(0),
            Call::Copy(0, 0, WIDTH, HEIGHT, GsColorFormat::R8),
            Call::Copy(0, 1, WIDTH / 2, HEIGHT / 2, GsColorFormat::R8g8),
            Call::InitEncodeCopy(1),
            Call::Copy(1, 0, WIDTH, HEIGHT, GsColorFormat::R8),
            Call::Copy(1, 1, WIDTH / 2, HEIGHT / 2, GsColorFormat::R8g8),
            Call::Render(BASE_WIDTH, BASE_HEIGHT, GsColorFormat::Rgba),
            Call::Output(WIDTH, HEIGHT, GsColorFormat::Rgba),
            Call::DestroyCopyAll,
            Call::DestroyRenderAndOutput,
        ]
    );
}
