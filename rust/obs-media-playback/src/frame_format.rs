//! The frame description of the media thread
//! (`shared/media-playback/media-playback/frame-format.c.h`, #7691 step 3a):
//! what a decoded FFmpeg frame's format, color values, line sizes and sample
//! rate become in the `obs_source_frame` and `obs_source_audio` that
//! `mp_media_next_video()` and `mp_media_next_audio()` send.
//!
//! Plain values in and out. The FFmpeg values are the [`av`] constants,
//! which `media.c.h` checks against libavutil's at compile time; the libobs
//! enums are `u32`s, as in the other ports.

/// The FFmpeg values the description reads (`frame-format.h`'s `MP_AV*`).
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
    let _ = av_format;
    obs::VIDEO_FORMAT_NONE
}

/// The OBS `audio_format` of an `AVSampleFormat`, `AUDIO_FORMAT_UNKNOWN` for
/// one OBS does not take.
#[must_use]
pub const fn audio_format(av_format: i32) -> u32 {
    let _ = av_format;
    obs::AUDIO_FORMAT_UNKNOWN
}

/// The OBS speaker layout for a channel count: `SPEAKERS_UNKNOWN` for none,
/// 7 and more than 8.
#[must_use]
pub const fn speakers(channels: u8) -> u32 {
    let _ = channels;
    obs::SPEAKERS_UNKNOWN
}

/// The OBS color space of an `AVColorSpace`, with its transfer
/// characteristic and primaries.
#[must_use]
pub const fn color_space(av_space: i32, av_trc: i32, av_primaries: i32) -> u32 {
    let _ = (av_space, av_trc, av_primaries);
    obs::VIDEO_CS_DEFAULT
}

/// The range of a frame: `force_range`, unless it is `VIDEO_RANGE_DEFAULT`;
/// then full for an `AVCOL_RANGE_JPEG` frame and the default for any other.
#[must_use]
pub const fn color_range(force_range: u32, av_range: i32) -> u32 {
    let _ = (force_range, av_range);
    obs::VIDEO_RANGE_DEFAULT
}

/// The OBS `video_trc` of an `AVColorTransferCharacteristic`.
#[must_use]
pub const fn trc(av_trc: i32) -> u32 {
    let _ = av_trc;
    obs::VIDEO_TRC_DEFAULT
}

/// A frame is stored bottom up: its first line size is negative and it has
/// no second plane.
#[must_use]
pub const fn flipped(linesize0: i32, linesize1: i32) -> bool {
    let _ = (linesize0, linesize1);
    false
}

/// The sample rate an audio frame is sent with at a playback speed in
/// percent.
#[must_use]
pub const fn audio_rate(sample_rate: i32, speed: i32) -> u32 {
    let _ = (sample_rate, speed);
    0
}
