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

use crate::clock::{self, Anchor, Preload};
use crate::frame_format::{self, obs};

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
/// with: the first `count` of `src`, the line sizes made positive, and for a
/// frame stored bottom up (`flip`) the first plane moved to its top line.
/// The move wraps as the C's pointer arithmetic does for a height or line
/// size FFmpeg never gives.
#[must_use]
pub fn planes(src: &SrcPlanes, count: usize, height: i32) -> Planes {
    let mut out = Planes {
        flip: frame_format::flipped(src.linesize[0], src.linesize[1]),
        ..Planes::default()
    };
    let count = count.min(MAX_PLANES);
    for i in 0..count {
        out.data[i] = src.data[i];
        out.linesize[i] = src.linesize[i].unsigned_abs();
    }

    if out.flip {
        // `(size_t)height - 1`: the int converts with sign extension.
        #[expect(clippy::cast_sign_loss)]
        let lines = (height as usize).wrapping_sub(1);
        let offset = (out.linesize[0] as usize).wrapping_mul(lines);
        out.data[0] = out.data[0].wrapping_sub(offset);
    }
    out
}

/// `mp_frame_build_audio()` (`mp_media_next_audio()`): when the decoded
/// audio frame is due, takes it and sends it to the audio callback in the
/// format OBS takes. A frame of a sample format OBS does not take is taken
/// and not sent.
pub fn build_audio<H: AudioHost + ?Sized>(host: &mut H) {
    let f = host.facts();
    if !f.clock.can_play(f.frame_ready, f.frame_pts) {
        return;
    }

    host.clear_ready();
    if !f.has_cb {
        return;
    }

    // The decoded frame is read only once it is due: before, it can be
    // missing.
    let fr = host.frame();
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let audio = Audio {
        data: fr.data,
        // `(uint8_t)` and `(uint32_t)` in the C.
        speakers: frame_format::speakers(fr.channels as u8),
        format: frame_format::audio_format(fr.format),
        frames: fr.nb_samples as u32,
        samples_per_sec: frame_format::audio_rate(fr.sample_rate, f.speed),
        timestamp: f.clock.frame_ts(f.frame_pts),
    };
    if audio.format == obs::AUDIO_FORMAT_UNKNOWN {
        return;
    }
    host.send(&audio);
}

/// `mp_frame_build_video()` (`mp_media_next_video()`): when the decoded
/// video frame is due (a preload: when there is one), takes it, builds the
/// video frame from it or from its conversion and sends it to the video
/// callback, or for a preload to the seek or the preload callback.
pub fn build_video<H: VideoHost + ?Sized>(host: &mut H, preload: bool) {
    let f = host.facts();

    if preload {
        if !f.frame_ready {
            return;
        }
    } else {
        if !f.clock.can_play(f.frame_ready, f.frame_pts) {
            return;
        }
        host.clear_ready();
        host.set_output(f.frame_pts.wrapping_sub(f.output_pts), f.frame_pts);
        if !f.has_cb {
            host.clear_scaled();
            return;
        }
    }

    // The decoded frame is read only once it is due: before, it can be
    // missing.
    let fr = host.frame();
    if fr.width == 0 || fr.height == 0 {
        if !preload {
            host.clear_scaled();
        }
        host.log_zero_size(fr.width, fr.height);
        return;
    }

    let (src, count) = if f.has_scaler {
        let ok = host.scale();
        if !preload {
            host.clear_scaled();
        }
        if !ok {
            return;
        }
        (host.scaled(), SCALED_PLANES)
    } else {
        if !preload {
            host.clear_scaled();
        }
        (fr.planes, MAX_PLANES)
    };
    let planes = planes(&src, count, fr.height);
    host.set_planes(&planes, count);

    let new_format = frame_format::video_format(f.scale_format);
    let new_space = frame_format::color_space(fr.colorspace, fr.color_trc, fr.color_primaries);
    let new_range = frame_format::color_range(f.force_range, fr.color_range);

    let mut format = f.cur_format;
    if new_format != f.cur_format || new_space != f.cur_space || new_range != f.cur_range {
        // A failed lookup sends nothing until the format or the colours
        // change again.
        format = new_format;
        if !host.set_color(new_format, new_space, new_range) {
            host.clear_format();
            return;
        }
    }
    if format == obs::VIDEO_FORMAT_NONE {
        return;
    }

    #[expect(clippy::cast_sign_loss)]
    host.set_fields(&Fields {
        timestamp: f.clock.frame_ts(f.frame_pts),
        width: fr.width as u32,
        height: fr.height as u32,
        max_luminance: f.max_luminance,
        flip: planes.flip,
        linear_alpha: f.is_linear_alpha,
        trc: frame_format::trc(fr.color_trc),
    });

    // Network media starts at its first keyframe.
    if !f.is_local_file && !f.got_first_keyframe {
        if !host.is_keyframe() {
            return;
        }
        host.set_keyed();
    }

    if preload {
        match clock::preload_target(f.seek_next_ts, f.has_seek_cb, f.request_preload) {
            Preload::Seek => host.send(Target::Seek),
            Preload::Frame => host.send(Target::Preload),
            Preload::None => {}
        }
    } else {
        host.send(Target::Play);
    }
}
