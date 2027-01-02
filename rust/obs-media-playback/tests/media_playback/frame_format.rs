//! Tier 1: the frame description (`obs_media_playback::frame_format`), what
//! `mp_media_next_video()` and `mp_media_next_audio()` in `media.c.h` make of
//! a decoded frame.

use obs_media_playback::frame_format::{self, ScaleSrc, av, obs};

#[test]
fn every_pixel_format_obs_takes_maps_to_its_obs_format() {
    let table = [
        (av::PIX_FMT_YUV420P, obs::VIDEO_FORMAT_I420),
        (av::PIX_FMT_YUYV422, obs::VIDEO_FORMAT_YUY2),
        (av::PIX_FMT_YUV422P, obs::VIDEO_FORMAT_I422),
        (av::PIX_FMT_YUV422P10LE, obs::VIDEO_FORMAT_I210),
        (av::PIX_FMT_YUV444P, obs::VIDEO_FORMAT_I444),
        (av::PIX_FMT_YUV444P12LE, obs::VIDEO_FORMAT_I412),
        (av::PIX_FMT_UYVY422, obs::VIDEO_FORMAT_UYVY),
        (av::PIX_FMT_YVYU422, obs::VIDEO_FORMAT_YVYU),
        (av::PIX_FMT_NV12, obs::VIDEO_FORMAT_NV12),
        (av::PIX_FMT_RGBA, obs::VIDEO_FORMAT_RGBA),
        (av::PIX_FMT_BGRA, obs::VIDEO_FORMAT_BGRA),
        (av::PIX_FMT_YUVA420P, obs::VIDEO_FORMAT_I40A),
        (av::PIX_FMT_YUV420P10LE, obs::VIDEO_FORMAT_I010),
        (av::PIX_FMT_YUVA422P, obs::VIDEO_FORMAT_I42A),
        (av::PIX_FMT_YUVA444P, obs::VIDEO_FORMAT_YUVA),
        (av::PIX_FMT_YUVA444P12LE, obs::VIDEO_FORMAT_YA2L),
        (av::PIX_FMT_BGR0, obs::VIDEO_FORMAT_BGRX),
        (av::PIX_FMT_P010LE, obs::VIDEO_FORMAT_P010),
    ];
    for (av_format, expected) in table {
        assert_eq!(
            frame_format::video_format(av_format),
            expected,
            "AVPixelFormat {av_format}"
        );
    }
}

#[test]
fn other_pixel_formats_are_none_and_the_scaler_converts_them() {
    // NONE, then formats OBS has no format for: RGB24 (2), GRAY8 (8),
    // the big-endian 10-bit 4:2:0 (61), P016LE (169), and values FFmpeg
    // does not use.
    for av_format in [
        av::PIX_FMT_NONE,
        2,
        8,
        61,
        169,
        -2,
        1000,
        i32::MIN,
        i32::MAX,
    ] {
        assert_eq!(
            frame_format::video_format(av_format),
            obs::VIDEO_FORMAT_NONE,
            "AVPixelFormat {av_format}"
        );
    }
}

#[test]
fn sample_formats_map_and_the_others_are_unknown() {
    let table = [
        (av::SAMPLE_FMT_U8, obs::AUDIO_FORMAT_U8BIT),
        (av::SAMPLE_FMT_S16, obs::AUDIO_FORMAT_16BIT),
        (av::SAMPLE_FMT_S32, obs::AUDIO_FORMAT_32BIT),
        (av::SAMPLE_FMT_FLT, obs::AUDIO_FORMAT_FLOAT),
        (av::SAMPLE_FMT_U8P, obs::AUDIO_FORMAT_U8BIT_PLANAR),
        (av::SAMPLE_FMT_S16P, obs::AUDIO_FORMAT_16BIT_PLANAR),
        (av::SAMPLE_FMT_S32P, obs::AUDIO_FORMAT_32BIT_PLANAR),
        (av::SAMPLE_FMT_FLTP, obs::AUDIO_FORMAT_FLOAT_PLANAR),
    ];
    for (av_format, expected) in table {
        assert_eq!(frame_format::audio_format(av_format), expected);
    }
    // NONE (-1), DBL (4), DBLP (9), S64 (10), S64P (11): mp_media_next_audio
    // drops these frames.
    for av_format in [-1, 4, 9, 10, 11, 12, i32::MIN, i32::MAX] {
        assert_eq!(
            frame_format::audio_format(av_format),
            obs::AUDIO_FORMAT_UNKNOWN,
            "AVSampleFormat {av_format}"
        );
    }
}

#[test]
fn channel_counts_map_to_layouts_and_7_has_none() {
    let expected = [
        obs::SPEAKERS_UNKNOWN,
        obs::SPEAKERS_MONO,
        obs::SPEAKERS_STEREO,
        obs::SPEAKERS_2POINT1,
        obs::SPEAKERS_4POINT0,
        obs::SPEAKERS_4POINT1,
        obs::SPEAKERS_5POINT1,
        obs::SPEAKERS_UNKNOWN,
        obs::SPEAKERS_7POINT1,
    ];
    for (channels, layout) in (0u8..).zip(expected) {
        assert_eq!(
            frame_format::speakers(channels),
            layout,
            "{channels} channels"
        );
    }
    for channels in 9..=u8::MAX {
        assert_eq!(frame_format::speakers(channels), obs::SPEAKERS_UNKNOWN);
    }
}

#[test]
fn bt709_is_srgb_only_with_the_srgb_curve() {
    assert_eq!(
        frame_format::color_space(av::COL_SPC_BT709, av::COL_TRC_BT709, 1),
        obs::VIDEO_CS_709
    );
    assert_eq!(
        frame_format::color_space(av::COL_SPC_BT709, av::COL_TRC_IEC61966_2_1, 1),
        obs::VIDEO_CS_SRGB
    );
    assert_eq!(
        frame_format::color_space(
            av::COL_SPC_BT709,
            av::COL_TRC_ARIB_STD_B67,
            av::COL_PRI_BT2020
        ),
        obs::VIDEO_CS_709,
        "a BT.709 matrix ignores the primaries"
    );
}

#[test]
fn the_sd_matrices_are_601_whatever_the_curve() {
    for space in [
        av::COL_SPC_FCC,
        av::COL_SPC_BT470BG,
        av::COL_SPC_SMPTE170M,
        av::COL_SPC_SMPTE240M,
    ] {
        for trc in [0, av::COL_TRC_IEC61966_2_1, av::COL_TRC_ARIB_STD_B67] {
            assert_eq!(
                frame_format::color_space(space, trc, av::COL_PRI_BT2020),
                obs::VIDEO_CS_601
            );
        }
    }
}

#[test]
fn bt2020_is_hlg_with_the_hlg_curve_and_pq_with_any_other() {
    assert_eq!(
        frame_format::color_space(av::COL_SPC_BT2020_NCL, av::COL_TRC_ARIB_STD_B67, 0),
        obs::VIDEO_CS_2100_HLG
    );
    assert_eq!(
        frame_format::color_space(av::COL_SPC_BT2020_NCL, av::COL_TRC_SMPTE2084, 0),
        obs::VIDEO_CS_2100_PQ
    );
    assert_eq!(
        frame_format::color_space(av::COL_SPC_BT2020_NCL, av::COL_TRC_BT709, 0),
        obs::VIDEO_CS_2100_PQ,
        "even with an SDR curve"
    );
}

#[test]
fn an_unknown_matrix_follows_the_bt2020_primaries() {
    // RGB (0), unspecified (2), BT2020_CL (10) and values FFmpeg does not
    // use.
    for space in [0, 2, 10, -1, i32::MAX] {
        assert_eq!(
            frame_format::color_space(space, av::COL_TRC_ARIB_STD_B67, av::COL_PRI_BT2020),
            obs::VIDEO_CS_2100_HLG
        );
        assert_eq!(
            frame_format::color_space(space, av::COL_TRC_SMPTE2084, av::COL_PRI_BT2020),
            obs::VIDEO_CS_2100_PQ
        );
        assert_eq!(
            frame_format::color_space(space, av::COL_TRC_ARIB_STD_B67, 1),
            obs::VIDEO_CS_DEFAULT
        );
    }
}

#[test]
fn a_forced_range_wins_over_the_frame() {
    for av_range in [0, 1, av::COL_RANGE_JPEG, 3, -1] {
        assert_eq!(
            frame_format::color_range(obs::VIDEO_RANGE_PARTIAL, av_range),
            obs::VIDEO_RANGE_PARTIAL
        );
        assert_eq!(
            frame_format::color_range(obs::VIDEO_RANGE_FULL, av_range),
            obs::VIDEO_RANGE_FULL
        );
    }
}

#[test]
fn without_a_forced_range_only_jpeg_range_is_full() {
    assert_eq!(
        frame_format::color_range(obs::VIDEO_RANGE_DEFAULT, av::COL_RANGE_JPEG),
        obs::VIDEO_RANGE_FULL
    );
    // Unspecified (0) and MPEG (1) are the default, not partial.
    for av_range in [0, 1, 3, -1, i32::MAX] {
        assert_eq!(
            frame_format::color_range(obs::VIDEO_RANGE_DEFAULT, av_range),
            obs::VIDEO_RANGE_DEFAULT
        );
    }
}

#[test]
fn the_sdr_curves_are_srgb_and_the_hdr_curves_their_own() {
    for trc in [
        av::COL_TRC_BT709,
        av::COL_TRC_GAMMA22,
        av::COL_TRC_GAMMA28,
        av::COL_TRC_SMPTE170M,
        av::COL_TRC_SMPTE240M,
        av::COL_TRC_IEC61966_2_1,
    ] {
        assert_eq!(frame_format::trc(trc), obs::VIDEO_TRC_SRGB, "trc {trc}");
    }
    assert_eq!(frame_format::trc(av::COL_TRC_SMPTE2084), obs::VIDEO_TRC_PQ);
    assert_eq!(
        frame_format::trc(av::COL_TRC_ARIB_STD_B67),
        obs::VIDEO_TRC_HLG
    );
    // Unspecified (2), linear (8), BT2020_10 (14) and others: the default.
    for trc in [0, 2, 8, 14, 17, -1, i32::MAX] {
        assert_eq!(frame_format::trc(trc), obs::VIDEO_TRC_DEFAULT, "trc {trc}");
    }
}

#[test]
fn only_a_packed_frame_with_a_negative_stride_is_flipped() {
    assert!(frame_format::flipped(-4096, 0));
    assert!(frame_format::flipped(i32::MIN, 0));
    assert!(!frame_format::flipped(4096, 0), "top down");
    assert!(!frame_format::flipped(0, 0));
    assert!(
        !frame_format::flipped(-1920, -960),
        "a planar frame is never flipped"
    );
    assert!(!frame_format::flipped(-1920, 960));
}

#[test]
fn the_audio_rate_scales_with_the_speed() {
    assert_eq!(frame_format::audio_rate(48_000, 100), 48_000);
    assert_eq!(frame_format::audio_rate(48_000, 50), 24_000);
    assert_eq!(frame_format::audio_rate(44_100, 200), 88_200);
    assert_eq!(frame_format::audio_rate(44_100, 1), 441);
    assert_eq!(
        frame_format::audio_rate(44_101, 1),
        441,
        "the division truncates"
    );
    assert_eq!(frame_format::audio_rate(0, 100), 0);
}

#[test]
fn a_negative_or_overflowing_rate_wraps() {
    // The C converts a negative quotient to uint32_t, which wraps.
    assert_eq!(
        frame_format::audio_rate(-48_000, 100),
        48_000u32.wrapping_neg()
    );
    // The C's int product overflows here, which is undefined; Rust wraps it.
    let product = i32::MAX.wrapping_mul(200);
    assert_eq!(
        frame_format::audio_rate(i32::MAX, 200),
        (product / 100).cast_unsigned()
    );
}

#[test]
fn every_color_space_the_scaler_has_maps_to_its_own() {
    let table = [
        (av::COL_SPC_BT709, av::SWS_CS_ITU709),
        (av::COL_SPC_FCC, av::SWS_CS_FCC),
        (av::COL_SPC_BT470BG, av::SWS_CS_ITU624),
        (av::COL_SPC_SMPTE170M, av::SWS_CS_SMPTE170M),
        (av::COL_SPC_SMPTE240M, av::SWS_CS_SMPTE240M),
        (av::COL_SPC_BT2020_NCL, av::SWS_CS_BT2020),
    ];
    for (av_space, expected) in table {
        assert_eq!(
            frame_format::sws_colorspace(av_space),
            expected,
            "AVColorSpace {av_space}"
        );
    }
}

#[test]
fn the_scaler_uses_bt709_for_any_other_color_space() {
    // AVCOL_SPC_RGB, _UNSPECIFIED, _RESERVED, _YCGCO, _BT2020_CL, _ICTCP and
    // values past the enum.
    for av_space in [0, 2, 3, 8, 10, 14, 17, -1, i32::MIN, i32::MAX] {
        assert_eq!(
            frame_format::sws_colorspace(av_space),
            av::SWS_CS_ITU709,
            "AVColorSpace {av_space}"
        );
    }
}

#[test]
fn the_scaler_range_is_full_only_for_jpeg_range() {
    assert_eq!(frame_format::sws_range(av::COL_RANGE_JPEG), 1);
    // AVCOL_RANGE_UNSPECIFIED, _MPEG, _NB and beyond.
    for av_range in [0, 1, 3, -1, i32::MIN, i32::MAX] {
        assert_eq!(
            frame_format::sws_range(av_range),
            0,
            "AVColorRange {av_range}"
        );
    }
}

const NV12_1080P: ScaleSrc = ScaleSrc {
    format: av::PIX_FMT_NV12,
    width: 1920,
    height: 1080,
    space: av::SWS_CS_ITU709,
    range: 0,
};

/// AV_PIX_FMT_YUV420P12LE, which OBS takes as I420 after conversion.
const YUV420P12: ScaleSrc = ScaleSrc {
    format: 123,
    ..NV12_1080P
};

#[test]
fn a_frame_in_the_scale_format_needs_no_scaler() {
    let none = frame_format::scale::NONE;
    assert_eq!(
        frame_format::scale_action(av::PIX_FMT_NV12, NV12_1080P, None),
        none
    );
    // A scaler built for an earlier frame is dropped.
    assert_eq!(
        frame_format::scale_action(av::PIX_FMT_NV12, NV12_1080P, Some(YUV420P12)),
        none
    );
}

#[test]
fn a_frame_without_a_scaler_gets_one() {
    assert_eq!(
        frame_format::scale_action(av::PIX_FMT_YUV420P, YUV420P12, None),
        frame_format::scale::REBUILD
    );
}

#[test]
fn the_scaler_is_kept_for_a_frame_like_the_last() {
    assert_eq!(
        frame_format::scale_action(av::PIX_FMT_YUV420P, YUV420P12, Some(YUV420P12)),
        frame_format::scale::KEEP
    );
}

#[test]
fn new_color_details_are_set_on_the_scaler() {
    let color = frame_format::scale::COLOR;
    let full = ScaleSrc {
        range: 1,
        ..YUV420P12
    };
    let bt601 = ScaleSrc {
        space: av::SWS_CS_SMPTE170M,
        ..YUV420P12
    };
    assert_eq!(
        frame_format::scale_action(av::PIX_FMT_YUV420P, full, Some(YUV420P12)),
        color
    );
    assert_eq!(
        frame_format::scale_action(av::PIX_FMT_YUV420P, bt601, Some(YUV420P12)),
        color
    );
}

#[test]
fn a_new_format_or_size_rebuilds_the_scaler() {
    let rebuild = frame_format::scale::REBUILD;
    // Each change also comes with new color details: the size or format
    // decides.
    for frame in [
        ScaleSrc {
            format: 124,
            ..YUV420P12
        },
        ScaleSrc {
            width: 1280,
            ..YUV420P12
        },
        ScaleSrc {
            height: 720,
            ..YUV420P12
        },
        ScaleSrc {
            width: 1280,
            range: 1,
            ..YUV420P12
        },
    ] {
        assert_eq!(
            frame_format::scale_action(av::PIX_FMT_YUV420P, frame, Some(YUV420P12)),
            rebuild,
            "{frame:?}"
        );
    }
}
