//! The frame description of the media thread
//! (`shared/media-playback/media-playback/frame-format.c.h`, #7691 step 3a):
//! what a decoded FFmpeg frame's format, color values, line sizes and sample
//! rate become in the `obs_source_frame` and `obs_source_audio` that
//! `mp_media_next_video()` and `mp_media_next_audio()` send, and what the
//! scaler does for each frame (step 3b).
//!
//! Plain values in and out. The FFmpeg values are the [`av`] constants,
//! which `media.c.h` checks against libavutil's at compile time; the libobs
//! enums are `u32`s, as in the other ports.

/// The FFmpeg values the description reads (`frame-format.h`'s `MP_AV*` and
/// `MP_SWS_CS_*`).
pub mod av {
    // enum AVPixelFormat
    pub const PIX_FMT_NONE: i32 = -1;
    pub const PIX_FMT_YUV420P: i32 = 0;
    pub const PIX_FMT_YUYV422: i32 = 1;
    pub const PIX_FMT_YUV422P: i32 = 4;
    pub const PIX_FMT_YUV444P: i32 = 5;
    pub const PIX_FMT_UYVY422: i32 = 15;
    pub const PIX_FMT_NV12: i32 = 23;
    pub const PIX_FMT_RGBA: i32 = 26;
    pub const PIX_FMT_BGRA: i32 = 28;
    pub const PIX_FMT_YUVA420P: i32 = 33;
    pub const PIX_FMT_YUV420P10LE: i32 = 62;
    pub const PIX_FMT_YUV422P10LE: i32 = 64;
    pub const PIX_FMT_YUVA422P: i32 = 78;
    pub const PIX_FMT_YUVA444P: i32 = 79;
    pub const PIX_FMT_YVYU422: i32 = 108;
    pub const PIX_FMT_BGR0: i32 = 121;
    pub const PIX_FMT_YUV444P12LE: i32 = 131;
    pub const PIX_FMT_P010LE: i32 = 158;
    pub const PIX_FMT_YUVA444P12LE: i32 = 187;

    // enum AVSampleFormat
    pub const SAMPLE_FMT_U8: i32 = 0;
    pub const SAMPLE_FMT_S16: i32 = 1;
    pub const SAMPLE_FMT_S32: i32 = 2;
    pub const SAMPLE_FMT_FLT: i32 = 3;
    pub const SAMPLE_FMT_U8P: i32 = 5;
    pub const SAMPLE_FMT_S16P: i32 = 6;
    pub const SAMPLE_FMT_S32P: i32 = 7;
    pub const SAMPLE_FMT_FLTP: i32 = 8;

    // enum AVColorSpace
    pub const COL_SPC_BT709: i32 = 1;
    pub const COL_SPC_FCC: i32 = 4;
    pub const COL_SPC_BT470BG: i32 = 5;
    pub const COL_SPC_SMPTE170M: i32 = 6;
    pub const COL_SPC_SMPTE240M: i32 = 7;
    pub const COL_SPC_BT2020_NCL: i32 = 9;

    // enum AVColorTransferCharacteristic
    pub const COL_TRC_BT709: i32 = 1;
    pub const COL_TRC_GAMMA22: i32 = 4;
    pub const COL_TRC_GAMMA28: i32 = 5;
    pub const COL_TRC_SMPTE170M: i32 = 6;
    pub const COL_TRC_SMPTE240M: i32 = 7;
    pub const COL_TRC_IEC61966_2_1: i32 = 13;
    pub const COL_TRC_SMPTE2084: i32 = 16;
    pub const COL_TRC_ARIB_STD_B67: i32 = 18;

    // enum AVColorPrimaries
    pub const COL_PRI_BT2020: i32 = 9;

    // enum AVColorRange
    pub const COL_RANGE_JPEG: i32 = 2;

    // The SWS_CS_* color spaces of libswscale/swscale.h
    pub const SWS_CS_ITU709: i32 = 1;
    pub const SWS_CS_FCC: i32 = 4;
    pub const SWS_CS_ITU624: i32 = 5;
    pub const SWS_CS_SMPTE170M: i32 = 5;
    pub const SWS_CS_SMPTE240M: i32 = 7;
    pub const SWS_CS_BT2020: i32 = 9;
}

/// The libobs values the description returns (`media-io/video-io.h` and
/// `audio-io.h`).
pub mod obs {
    // enum video_format
    pub const VIDEO_FORMAT_NONE: u32 = 0;
    pub const VIDEO_FORMAT_I420: u32 = 1;
    pub const VIDEO_FORMAT_NV12: u32 = 2;
    pub const VIDEO_FORMAT_YVYU: u32 = 3;
    pub const VIDEO_FORMAT_YUY2: u32 = 4;
    pub const VIDEO_FORMAT_UYVY: u32 = 5;
    pub const VIDEO_FORMAT_RGBA: u32 = 6;
    pub const VIDEO_FORMAT_BGRA: u32 = 7;
    pub const VIDEO_FORMAT_BGRX: u32 = 8;
    pub const VIDEO_FORMAT_I444: u32 = 10;
    pub const VIDEO_FORMAT_I422: u32 = 12;
    pub const VIDEO_FORMAT_I40A: u32 = 13;
    pub const VIDEO_FORMAT_I42A: u32 = 14;
    pub const VIDEO_FORMAT_YUVA: u32 = 15;
    pub const VIDEO_FORMAT_I010: u32 = 17;
    pub const VIDEO_FORMAT_P010: u32 = 18;
    pub const VIDEO_FORMAT_I210: u32 = 19;
    pub const VIDEO_FORMAT_I412: u32 = 20;
    pub const VIDEO_FORMAT_YA2L: u32 = 21;

    // enum audio_format
    pub const AUDIO_FORMAT_UNKNOWN: u32 = 0;
    pub const AUDIO_FORMAT_U8BIT: u32 = 1;
    pub const AUDIO_FORMAT_16BIT: u32 = 2;
    pub const AUDIO_FORMAT_32BIT: u32 = 3;
    pub const AUDIO_FORMAT_FLOAT: u32 = 4;
    pub const AUDIO_FORMAT_U8BIT_PLANAR: u32 = 5;
    pub const AUDIO_FORMAT_16BIT_PLANAR: u32 = 6;
    pub const AUDIO_FORMAT_32BIT_PLANAR: u32 = 7;
    pub const AUDIO_FORMAT_FLOAT_PLANAR: u32 = 8;

    // enum speaker_layout
    pub const SPEAKERS_UNKNOWN: u32 = 0;
    pub const SPEAKERS_MONO: u32 = 1;
    pub const SPEAKERS_STEREO: u32 = 2;
    pub const SPEAKERS_2POINT1: u32 = 3;
    pub const SPEAKERS_4POINT0: u32 = 4;
    pub const SPEAKERS_4POINT1: u32 = 5;
    pub const SPEAKERS_5POINT1: u32 = 6;
    pub const SPEAKERS_7POINT1: u32 = 8;

    // enum video_colorspace
    pub const VIDEO_CS_DEFAULT: u32 = 0;
    pub const VIDEO_CS_601: u32 = 1;
    pub const VIDEO_CS_709: u32 = 2;
    pub const VIDEO_CS_SRGB: u32 = 3;
    pub const VIDEO_CS_2100_PQ: u32 = 4;
    pub const VIDEO_CS_2100_HLG: u32 = 5;

    // enum video_range_type
    pub const VIDEO_RANGE_DEFAULT: u32 = 0;
    pub const VIDEO_RANGE_PARTIAL: u32 = 1;
    pub const VIDEO_RANGE_FULL: u32 = 2;

    // enum video_trc
    pub const VIDEO_TRC_DEFAULT: u32 = 0;
    pub const VIDEO_TRC_SRGB: u32 = 1;
    pub const VIDEO_TRC_PQ: u32 = 2;
    pub const VIDEO_TRC_HLG: u32 = 3;
}

/// The OBS `video_format` of an `AVPixelFormat`, `VIDEO_FORMAT_NONE` for
/// one OBS does not take.
#[must_use]
pub const fn video_format(av_format: i32) -> u32 {
    match av_format {
        av::PIX_FMT_YUV420P => obs::VIDEO_FORMAT_I420,
        av::PIX_FMT_YUYV422 => obs::VIDEO_FORMAT_YUY2,
        av::PIX_FMT_YUV422P => obs::VIDEO_FORMAT_I422,
        av::PIX_FMT_YUV422P10LE => obs::VIDEO_FORMAT_I210,
        av::PIX_FMT_YUV444P => obs::VIDEO_FORMAT_I444,
        av::PIX_FMT_YUV444P12LE => obs::VIDEO_FORMAT_I412,
        av::PIX_FMT_UYVY422 => obs::VIDEO_FORMAT_UYVY,
        av::PIX_FMT_YVYU422 => obs::VIDEO_FORMAT_YVYU,
        av::PIX_FMT_NV12 => obs::VIDEO_FORMAT_NV12,
        av::PIX_FMT_RGBA => obs::VIDEO_FORMAT_RGBA,
        av::PIX_FMT_BGRA => obs::VIDEO_FORMAT_BGRA,
        av::PIX_FMT_YUVA420P => obs::VIDEO_FORMAT_I40A,
        av::PIX_FMT_YUV420P10LE => obs::VIDEO_FORMAT_I010,
        av::PIX_FMT_YUVA422P => obs::VIDEO_FORMAT_I42A,
        av::PIX_FMT_YUVA444P => obs::VIDEO_FORMAT_YUVA,
        av::PIX_FMT_YUVA444P12LE => obs::VIDEO_FORMAT_YA2L,
        av::PIX_FMT_BGR0 => obs::VIDEO_FORMAT_BGRX,
        av::PIX_FMT_P010LE => obs::VIDEO_FORMAT_P010,
        // AV_PIX_FMT_NONE and every format OBS does not take.
        _ => obs::VIDEO_FORMAT_NONE,
    }
}

/// The OBS `audio_format` of an `AVSampleFormat`, `AUDIO_FORMAT_UNKNOWN` for
/// one OBS does not take.
#[must_use]
pub const fn audio_format(av_format: i32) -> u32 {
    match av_format {
        av::SAMPLE_FMT_U8 => obs::AUDIO_FORMAT_U8BIT,
        av::SAMPLE_FMT_S16 => obs::AUDIO_FORMAT_16BIT,
        av::SAMPLE_FMT_S32 => obs::AUDIO_FORMAT_32BIT,
        av::SAMPLE_FMT_FLT => obs::AUDIO_FORMAT_FLOAT,
        av::SAMPLE_FMT_U8P => obs::AUDIO_FORMAT_U8BIT_PLANAR,
        av::SAMPLE_FMT_S16P => obs::AUDIO_FORMAT_16BIT_PLANAR,
        av::SAMPLE_FMT_S32P => obs::AUDIO_FORMAT_32BIT_PLANAR,
        av::SAMPLE_FMT_FLTP => obs::AUDIO_FORMAT_FLOAT_PLANAR,
        _ => obs::AUDIO_FORMAT_UNKNOWN,
    }
}

/// The OBS speaker layout for a channel count: `SPEAKERS_UNKNOWN` for none,
/// 7 and more than 8.
#[must_use]
pub const fn speakers(channels: u8) -> u32 {
    match channels {
        1 => obs::SPEAKERS_MONO,
        2 => obs::SPEAKERS_STEREO,
        3 => obs::SPEAKERS_2POINT1,
        4 => obs::SPEAKERS_4POINT0,
        5 => obs::SPEAKERS_4POINT1,
        6 => obs::SPEAKERS_5POINT1,
        8 => obs::SPEAKERS_7POINT1,
        _ => obs::SPEAKERS_UNKNOWN,
    }
}

/// The Rec. 2100 space of a wide-gamut frame: HLG with the HLG curve, PQ
/// with any other.
const fn rec2100(av_trc: i32) -> u32 {
    if av_trc == av::COL_TRC_ARIB_STD_B67 {
        obs::VIDEO_CS_2100_HLG
    } else {
        obs::VIDEO_CS_2100_PQ
    }
}

/// The OBS color space of an `AVColorSpace`, with its transfer
/// characteristic and primaries.
#[must_use]
pub const fn color_space(av_space: i32, av_trc: i32, av_primaries: i32) -> u32 {
    match av_space {
        av::COL_SPC_BT709 if av_trc == av::COL_TRC_IEC61966_2_1 => obs::VIDEO_CS_SRGB,
        av::COL_SPC_BT709 => obs::VIDEO_CS_709,
        av::COL_SPC_FCC | av::COL_SPC_BT470BG | av::COL_SPC_SMPTE170M | av::COL_SPC_SMPTE240M => {
            obs::VIDEO_CS_601
        }
        av::COL_SPC_BT2020_NCL => rec2100(av_trc),
        // Any other matrix: the primaries decide.
        _ if av_primaries == av::COL_PRI_BT2020 => rec2100(av_trc),
        _ => obs::VIDEO_CS_DEFAULT,
    }
}

/// The range of a frame: `force_range`, unless it is `VIDEO_RANGE_DEFAULT`;
/// then full for an `AVCOL_RANGE_JPEG` frame and the default for any other.
#[must_use]
pub const fn color_range(force_range: u32, av_range: i32) -> u32 {
    if force_range != obs::VIDEO_RANGE_DEFAULT {
        force_range
    } else if av_range == av::COL_RANGE_JPEG {
        obs::VIDEO_RANGE_FULL
    } else {
        obs::VIDEO_RANGE_DEFAULT
    }
}

/// The OBS `video_trc` of an `AVColorTransferCharacteristic`.
#[must_use]
pub const fn trc(av_trc: i32) -> u32 {
    match av_trc {
        av::COL_TRC_BT709
        | av::COL_TRC_GAMMA22
        | av::COL_TRC_GAMMA28
        | av::COL_TRC_SMPTE170M
        | av::COL_TRC_SMPTE240M
        | av::COL_TRC_IEC61966_2_1 => obs::VIDEO_TRC_SRGB,
        av::COL_TRC_SMPTE2084 => obs::VIDEO_TRC_PQ,
        av::COL_TRC_ARIB_STD_B67 => obs::VIDEO_TRC_HLG,
        _ => obs::VIDEO_TRC_DEFAULT,
    }
}

/// A frame is stored bottom up: its first line size is negative and it has
/// no second plane.
#[must_use]
pub const fn flipped(linesize0: i32, linesize1: i32) -> bool {
    linesize0 < 0 && linesize1 == 0
}

/// The sample rate an audio frame is sent with at a playback speed in
/// percent. The product wraps where it overflows an `int`, which is
/// undefined in the C; a negative rate wraps to a large one, as the C's
/// conversion to `uint32_t` does.
#[must_use]
pub const fn audio_rate(sample_rate: i32, speed: i32) -> u32 {
    (sample_rate.wrapping_mul(speed) / 100).cast_unsigned()
}

// The scaler of the media thread converts a frame OBS does not take to the
// closest format it does (`mp_media_check_scaling()` in `media.c.h`).

/// The `SWS_CS_*` color space the scaler uses for an `AVColorSpace`: BT.709
/// for one it has none for.
#[must_use]
pub const fn sws_colorspace(av_space: i32) -> i32 {
    match av_space {
        av::COL_SPC_FCC => av::SWS_CS_FCC,
        av::COL_SPC_BT470BG => av::SWS_CS_ITU624,
        av::COL_SPC_SMPTE170M => av::SWS_CS_SMPTE170M,
        av::COL_SPC_SMPTE240M => av::SWS_CS_SMPTE240M,
        av::COL_SPC_BT2020_NCL => av::SWS_CS_BT2020,
        // AVCOL_SPC_BT709 and every space the scaler has no matrix for.
        _ => av::SWS_CS_ITU709,
    }
}

/// The scaler's range of an `AVColorRange`: 1 (full) for `AVCOL_RANGE_JPEG`,
/// else 0.
#[must_use]
pub const fn sws_range(av_range: i32) -> i32 {
    if av_range == av::COL_RANGE_JPEG { 1 } else { 0 }
}

/// A frame as the scaler sees it, or the frame the scaler was built for
/// (`struct mp_format_scale_src`): its `AVPixelFormat`, size, and
/// [`sws_colorspace`] and [`sws_range`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScaleSrc {
    pub format: i32,
    pub width: i32,
    pub height: i32,
    pub space: i32,
    pub range: i32,
}

/// What the scaler does for a frame (`enum mp_format_scale`).
pub mod scale {
    /// The frame is in the scale format: no scaler, drop one there is.
    pub const NONE: u32 = 0;
    /// The scaler converts the frame as it is.
    pub const KEEP: u32 = 1;
    /// Same format and size, new color details: set them on the scaler.
    pub const COLOR: u32 = 2;
    /// No scaler, or one for another format or size: build a new one.
    pub const REBUILD: u32 = 3;
}

/// What the scaler does for `frame` ([`scale`]). `scale_format` is the
/// closest format OBS takes to the frame's; `scaler` is the frame the scaler
/// was built for, `None` while there is no scaler. Each frame is checked: the
/// format, size and color details of a stream can change from one frame to
/// the next.
#[must_use]
pub const fn scale_action(scale_format: i32, frame: ScaleSrc, scaler: Option<ScaleSrc>) -> u32 {
    if scale_format == frame.format {
        return scale::NONE;
    }
    match scaler {
        Some(s)
            if s.format == frame.format && s.width == frame.width && s.height == frame.height =>
        {
            if s.space == frame.space && s.range == frame.range {
                scale::KEEP
            } else {
                scale::COLOR
            }
        }
        _ => scale::REBUILD,
    }
}
