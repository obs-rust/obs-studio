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
pub fn reset_video<H: Host>(_host: &mut H, _info: impl FnOnce() -> Info) -> i32 {
    todo!()
}

/// `obs_reset_video_internal()`: the output size aligned, the graphics device
/// created when there is none, the settings logged, the source profiler's video
/// reset and the video itself initialized.
pub fn reset_video_internal<H: Host>(_host: &mut H, _info: &mut Info) -> i32 {
    todo!()
}
