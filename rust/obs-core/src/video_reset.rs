//! `obs_reset_video()` and `obs_reset_video_internal()`, from
//! `libobs/obs-video-reset.c.h`: the gates that refuse a reset while video runs
//! or an output is starting, the re-pointing of the mixes across the reset, and
//! the graphics device, settings log and video the reset sets up.
//!
//! [`Host`] is the seam: every method is one step of the original, in the order
//! the original took it. The gates are [`crate::core_setup_rules::video_gate`],
//! the alignment and the scale type name are [`crate::video_plan`]'s, and the
//! format, colours and range names are the C `enum video_format`,
//! `enum video_colorspace` and `enum video_range_type` lookups.

use crate::core_setup_rules::{VideoGate, VideoStep, video_gate};
use crate::video_plan::{ObsScaleType, align_output_size, scale_type_name};

/// `OBS_VIDEO_SUCCESS`.
pub const SUCCESS: i32 = 0;
/// `OBS_VIDEO_FAIL`.
pub const FAIL: i32 = -1;
/// `OBS_VIDEO_INVALID_PARAM`.
pub const INVALID_PARAM: i32 = -3;
/// `OBS_VIDEO_CURRENTLY_ACTIVE`.
pub const CURRENTLY_ACTIVE: i32 = -4;

/// The `struct obs_video_info` fields the reset reads and changes. `graphics_module`
/// and `adapter` are not read by it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub fps_num: u32,
    pub fps_den: u32,
    pub base_width: u32,
    pub base_height: u32,
    pub output_width: u32,
    pub output_height: u32,
    /// A C `enum video_format` value.
    pub output_format: i32,
    /// A C `enum video_colorspace` value.
    pub output_colorspace: i32,
    /// A C `enum video_range_type` value.
    pub range: i32,
    /// A C `enum obs_scale_type` value.
    pub scale_type: i32,
}

/// The colours and range the YUV mode names, when the format is YUV.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Yuv {
    pub colorspace: &'static str,
    pub range: &'static str,
}

/// One `blog(LOG_INFO, ...)` line of the reset, the original's two.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    /// The rule above the block.
    Separator,
    /// The settings block.
    Settings {
        base_width: u32,
        base_height: u32,
        output_width: u32,
        output_height: u32,
        scale_type: &'static str,
        fps_num: u32,
        fps_den: u32,
        format: &'static str,
        /// None when the format is not YUV, which logs `None` and nothing
        /// else.
        yuv: Option<Yuv>,
    },
}

/// The core the reset reads and changes: one method per step of the original,
/// in the order it took them. The freed mixes and the unbound encoders are the
/// host's between the calls, as they were the C function's locals.
pub trait Host {
    fn core_present(&mut self) -> bool;
    /// Keeps every other reset out until `unlock_reset()` (#6495). The same
    /// thread can take it again: a signal handler runs inside the reset.
    fn lock_reset(&mut self);
    fn unlock_reset(&mut self);
    fn video_active(&mut self) -> bool;
    fn outputs_starting(&mut self) -> bool;
    fn output_size_valid(&mut self, width: u32, height: u32) -> bool;
    fn base_size_valid(&mut self, width: u32, height: u32) -> bool;

    fn collect_mix_videos(&mut self);
    /// `signal_handler_signal(obs->signals, "core_video_release", ...)`.
    fn signal_core_video_release(&mut self);
    fn unbind_encoders(&mut self);
    fn stop_video(&mut self);
    fn free_canvas_mixes(&mut self);
    fn free_video(&mut self);
    fn repoint_outputs(&mut self);
    fn rebind_encoders(&mut self);
    fn release_freed_videos(&mut self);

    /// Writes the aligned output size into the caller's `struct obs_video_info`
    /// before the graphics device and the video see it.
    fn set_output_size(&mut self, width: u32, height: u32);
    fn graphics_present(&mut self) -> bool;
    fn init_graphics(&mut self) -> i32;
    fn free_graphics(&mut self);
    fn log(&mut self, line: Line);
    fn profiler_reset_video(&mut self);
    fn init_video(&mut self) -> i32;
}

/// The `OBS_VIDEO_*` code a gate answers, and whether that code lets the reset
/// go on.
fn refusal(step: VideoStep, value: bool) -> Option<i32> {
    match video_gate(step, value) {
        VideoGate::Go => None,
        VideoGate::Fail => Some(FAIL),
        VideoGate::CurrentlyActive => Some(CURRENTLY_ACTIVE),
        VideoGate::InvalidParam => Some(INVALID_PARAM),
    }
}

/// `obs_reset_video()`: the gates, in order, each asked after its own read, so
/// a step is taken only when every gate before it passed; then the mixes are
/// collected, dropped by the plugins, and freed, the video is reset, and the
/// outputs and encoders are moved to the new mixes.
///
/// `info` is read once, after every gate passed: the original read nothing of
/// the caller's struct before its output-size gate, so a caller that passed a
/// null one reached that gate and no further. Nothing between the read and the
/// write-back can change the struct — the steps there take the core's locks,
/// not the caller's struct.
pub fn reset_video<H: Host>(host: &mut H, info: impl FnOnce() -> Info) -> i32 {
    let core = host.core_present();
    if let Some(code) = refusal(VideoStep::Core, core) {
        return code;
    }

    // A reset joins the graphics thread and frees the mixes: a second one
    // waits here, and its gates then read the state the first one left.
    host.lock_reset();
    let ret = reset_video_locked(host, info);
    host.unlock_reset();
    ret
}

/// The reset itself, with the reset lock held.
fn reset_video_locked<H: Host>(host: &mut H, info: impl FnOnce() -> Info) -> i32 {
    // Don't allow changing of video settings if active, or about to be.
    let active = host.video_active();
    if let Some(code) = refusal(VideoStep::Active, active) {
        return code;
    }
    let starting = host.outputs_starting();
    if let Some(code) = refusal(VideoStep::Starting, starting) {
        return code;
    }
    // Neither check above is a snapshot: an output already connecting can
    // finish between them. The reset lock holds off new starts; ask again
    // before anything is torn down.
    let active = host.video_active();
    if let Some(code) = refusal(VideoStep::Active, active) {
        return code;
    }

    // The caller's struct is read here, as the original's output-size gate
    // did, and by then no gate can turn the reset around.
    let mut info = info();
    let output_size = host.output_size_valid(info.output_width, info.output_height);
    if let Some(code) = refusal(VideoStep::OutputSize, output_size) {
        return code;
    }
    let base_size = host.base_size_valid(info.base_width, info.base_height);
    if let Some(code) = refusal(VideoStep::BaseSize, base_size) {
        return code;
    }

    // The frame interval is fps_den / fps_num.
    if info.fps_num == 0 || info.fps_den == 0 {
        return INVALID_PARAM;
    }

    host.collect_mix_videos();
    host.signal_core_video_release();
    host.unbind_encoders();
    host.stop_video();
    host.free_canvas_mixes();
    host.free_video();

    let ret = reset_video_internal(host, &mut info);

    host.repoint_outputs();
    host.rebind_encoders();
    host.release_freed_videos();
    ret
}

/// `obs_reset_video_internal()`: the output size aligned, the graphics device
/// created when there is none, the settings logged, the source profiler's video
/// reset and the video itself initialized.
pub fn reset_video_internal<H: Host>(host: &mut H, info: &mut Info) -> i32 {
    let (width, height) = align_output_size(info.output_width, info.output_height);
    info.output_width = width;
    info.output_height = height;
    host.set_output_size(width, height);

    if !host.graphics_present() {
        let errorcode = host.init_graphics();
        if errorcode != SUCCESS {
            host.free_graphics();
            return errorcode;
        }
    }

    host.log(Line::Separator);
    host.log(settings_line(info));
    host.profiler_reset_video();

    host.init_video()
}

/// The settings block the original formats from the info.
fn settings_line(info: &Info) -> Line {
    let scale_type = scale_type_name(ObsScaleType::from_c(info.scale_type))
        .to_str()
        .unwrap_or("");
    let format = obs_media_io::ffi::video_io::get_video_format_name(info.output_format);
    let yuv = obs_media_io::ffi::video_io::format_is_yuv(info.output_format).then_some(Yuv {
        colorspace: obs_media_io::ffi::video_io::get_video_colorspace_name(info.output_colorspace),
        range: obs_media_io::ffi::video_io::get_video_range_name(info.output_format, info.range),
    });

    Line::Settings {
        base_width: info.base_width,
        base_height: info.base_height,
        output_width: info.output_width,
        output_height: info.output_height,
        scale_type,
        fps_num: info.fps_num,
        fps_den: info.fps_den,
        format,
        yuv,
    }
}
