//! The frame build of the media (`media-playback/frame-build.h`, step 5e of
//! #7691): how `mp_media_next_audio()` and `mp_media_next_video()` turn the
//! decoded frame into the audio or the video frame OBS takes, and where they
//! send it.
//!
//! The build calls the media only through [`AudioHost`] and [`VideoHost`]:
//! the decoder's frame, the scaler, the colour matrix lookup, the keyframe
//! check, the log and the callbacks stay in `media.c.h`, which implements
//! them for the hybrid build through C tables (see
//! [`crate::ffi::frame_build`]).

use core::ptr;

use crate::clock::{self, Anchor};

/// `MAX_AV_PLANES`.
pub const MAX_PLANES: usize = 8;

/// The planes a converted frame has (`scale_pic`).
pub const SCALED_PLANES: usize = 4;

/// `struct mp_build_clock`: where the timestamps of the playback stand.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clock {
    pub full_decode: bool,
    pub next_pts_ns: i64,
    pub base_ts: i64,
    pub start_ts: i64,
    pub play_sys_ts: i64,
    pub base_sys_ts: i64,
}

impl Clock {
    const fn can_play(&self, frame_ready: bool, frame_pts: i64) -> bool {
        clock::can_play(self.full_decode, frame_ready, frame_pts, self.next_pts_ns)
    }

    const fn frame_ts(&self, frame_pts: i64) -> u64 {
        clock::frame_ts(
            self.full_decode,
            frame_pts,
            Anchor {
                base_ts: self.base_ts,
                start_ts: self.start_ts,
                play_sys_ts: self.play_sys_ts,
                base_sys_ts: self.base_sys_ts,
            },
        )
    }
}

/// `struct mp_build_src_planes`: the planes of a decoded or converted frame,
/// as FFmpeg gives them; a negative line size is a frame stored bottom up.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SrcPlanes {
    pub data: [*mut u8; MAX_PLANES],
    pub linesize: [i32; MAX_PLANES],
}

impl Default for SrcPlanes {
    fn default() -> Self {
        Self {
            data: [ptr::null_mut(); MAX_PLANES],
            linesize: [0; MAX_PLANES],
        }
    }
}

/// `struct mp_build_planes`: the planes a video frame is sent with.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Planes {
    pub data: [*mut u8; MAX_PLANES],
    pub linesize: [u32; MAX_PLANES],
    pub flip: bool,
}

impl Default for Planes {
    fn default() -> Self {
        Self {
            data: [ptr::null_mut(); MAX_PLANES],
            linesize: [0; MAX_PLANES],
            flip: false,
        }
    }
}

/// `struct mp_build_audio_facts`: what [`build_audio`] reads of the media
/// first.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioFacts {
    pub clock: Clock,
    pub frame_ready: bool,
    pub frame_pts: i64,
    /// An audio callback takes the frames.
    pub has_cb: bool,
    /// The playback speed in percent.
    pub speed: i32,
}

impl Default for AudioFacts {
    fn default() -> Self {
        Self {
            clock: Clock::default(),
            frame_ready: false,
            frame_pts: 0,
            has_cb: false,
            speed: 100,
        }
    }
}

/// `struct mp_build_audio_frame`: the decoded audio frame (the `AVFrame`),
/// read once it is taken.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioFrame {
    pub data: [*mut u8; MAX_PLANES],
    pub sample_rate: i32,
    pub channels: i32,
    /// The `AVSampleFormat`.
    pub format: i32,
    pub nb_samples: i32,
}

impl Default for AudioFrame {
    fn default() -> Self {
        Self {
            data: [ptr::null_mut(); MAX_PLANES],
            sample_rate: 0,
            channels: 0,
            format: 0,
            nb_samples: 0,
        }
    }
}

/// `struct mp_build_audio`: the audio frame [`build_audio`] sends.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Audio {
    pub data: [*mut u8; MAX_PLANES],
    pub frames: u32,
    /// `enum speaker_layout`.
    pub speakers: u32,
    /// `enum audio_format`.
    pub format: u32,
    pub samples_per_sec: u32,
    pub timestamp: u64,
}

/// `struct mp_build_video_facts`: what [`build_video`] reads of the media
/// first.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VideoFacts {
    pub clock: Clock,
    pub frame_ready: bool,
    pub frame_pts: i64,
    /// The pts of the frame sent last.
    pub output_pts: i64,
    /// A video callback takes the frames.
    pub has_cb: bool,
    /// A seek callback takes the frame a seek stopped at.
    pub has_seek_cb: bool,
    pub request_preload: bool,
    pub seek_next_ts: bool,
    /// A scaler converts the frames.
    pub has_scaler: bool,
    pub is_local_file: bool,
    pub is_linear_alpha: bool,
    pub got_first_keyframe: bool,
    /// `enum video_range_type`.
    pub force_range: u32,
    /// The `AVPixelFormat` the scaler converts to.
    pub scale_format: i32,
    /// The `enum video_format`, `video_colorspace` and `video_range_type`
    /// of the frame built last.
    pub cur_format: u32,
    pub cur_space: u32,
    pub cur_range: u32,
    pub max_luminance: u16,
}

/// `struct mp_build_video_frame`: the decoded video frame (the `AVFrame`),
/// read once it is taken.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VideoFrame {
    pub planes: SrcPlanes,
    pub width: i32,
    pub height: i32,
    pub colorspace: i32,
    pub color_trc: i32,
    pub color_primaries: i32,
    pub color_range: i32,
}

/// `struct mp_build_fields`: the fields of the video frame [`build_video`]
/// sets once its format is known.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fields {
    pub timestamp: u64,
    pub width: u32,
    pub height: u32,
    pub max_luminance: u16,
    pub flip: bool,
    pub linear_alpha: bool,
    /// `enum video_trc`.
    pub trc: u32,
}

/// `enum mp_build_target`: who takes a video frame.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Target {
    /// The video callback.
    #[default]
    Play,
    /// The seek callback: the frame a seek stopped at.
    Seek,
    /// The preload callback.
    Preload,
}

/// The steps of the media [`build_audio`] calls (`struct
/// mp_build_audio_host`).
pub trait AudioHost {
    fn facts(&mut self) -> AudioFacts;
    /// The decoded frame was taken.
    fn clear_ready(&mut self);
    fn frame(&mut self) -> AudioFrame;
    /// Gives the frame to the audio callback.
    fn send(&mut self, audio: &Audio);
}

/// The steps of the media [`build_video`] calls (`struct
/// mp_build_video_host`).
pub trait VideoHost {
    fn facts(&mut self) -> VideoFacts;
    /// The decoded frame was taken.
    fn clear_ready(&mut self);
    fn frame(&mut self) -> VideoFrame;
    /// The output interval and pts of the frames sent.
    fn set_output(&mut self, interval: i64, pts: i64);
    /// The converted frame is used up.
    fn clear_scaled(&mut self);
    /// Logs a frame of zero width or height.
    fn log_zero_size(&mut self, width: i32, height: i32);
    /// Converts the frame unless it is converted; `false` when it failed.
    fn scale(&mut self) -> bool;
    /// The planes of the converted frame.
    fn scaled(&mut self) -> SrcPlanes;
    /// Sets the first `count` planes of the frame.
    fn set_planes(&mut self, planes: &Planes, count: usize);
    /// Sets the frame's format and range and looks up its colour matrix for
    /// `space`, then keeps `space` and `range` as the current ones; `false`
    /// when the lookup failed.
    fn set_color(&mut self, format: u32, space: u32, range: u32) -> bool;
    /// The frame has no format: none is sent until the next change.
    fn clear_format(&mut self);
    fn set_fields(&mut self, fields: &Fields);
    /// The decoded frame is a keyframe.
    fn is_keyframe(&mut self) -> bool;
    fn set_keyed(&mut self);
    /// Gives the frame to `target`.
    fn send(&mut self, target: Target);
}

/// `mp_frame_build_planes()`: the planes a frame of `height` lines is sent
/// with. Not ported yet (RED).
#[must_use]
pub fn planes(_src: &SrcPlanes, _count: usize, _height: i32) -> Planes {
    Planes::default()
}

/// `mp_frame_build_audio()` (`mp_media_next_audio()`). Not ported yet (RED).
pub fn build_audio<H: AudioHost + ?Sized>(_host: &mut H) {}

/// `mp_frame_build_video()` (`mp_media_next_video()`). Not ported yet (RED).
pub fn build_video<H: VideoHost + ?Sized>(_host: &mut H, _preload: bool) {}
