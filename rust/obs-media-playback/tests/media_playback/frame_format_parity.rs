//! Tier 3: the Rust `mp_format_*` against the original C (`frame-format.c.h`,
//! built as `obs_c_oracle::media_frame_format`). Every function is pure, so
//! each case calls both with the same values and compares what they return.
//!
//! The mappings take every value of their FFmpeg enum and more: each runs
//! over a range well past the largest FFmpeg value it reads, plus the `int`
//! extremes. The channel count runs over every `u8`. The scaler decision runs
//! over every combination of two values per field of the frame and the
//! scaler, with and without a scaler.
//!
//! Where the port differs on purpose: `mp_format_audio_rate` wraps when
//! `sample_rate * speed` overflows an `int`, which is undefined in the C.
//! The parity cases stay where the product fits (Tier 1 covers the wrap).

use obs_c_oracle::media_frame_format::{
    OracleScaleSrc, oracle_mp_format_audio, oracle_mp_format_audio_rate,
    oracle_mp_format_color_range, oracle_mp_format_color_space, oracle_mp_format_flipped,
    oracle_mp_format_scale, oracle_mp_format_speakers, oracle_mp_format_sws_colorspace,
    oracle_mp_format_sws_range, oracle_mp_format_trc, oracle_mp_format_video,
};
use obs_media_playback::ffi::frame_format as rust;
use obs_media_playback::frame_format::ScaleSrc;
use proptest::prelude::*;

/// Past every value of the FFmpeg enums the description reads (the largest
/// is `AV_PIX_FMT_YUVA444P12LE`, 187; `AV_PIX_FMT_NB` is 267 in FFmpeg 8),
/// then the extremes.
fn enum_values() -> impl Iterator<Item = i32> {
    (-4..=320).chain([i32::MIN, i32::MIN + 1, i32::MAX - 1, i32::MAX])
}

/// The color values a frame can have: every FFmpeg color enum ends below 32.
fn color_values() -> impl Iterator<Item = i32> + Clone {
    (-2..=32).chain([i32::MIN, i32::MAX])
}

#[test]
fn video_format_matches_the_c_for_every_value() {
    for av_format in enum_values() {
        // SAFETY: a pure C function.
        let c = unsafe { oracle_mp_format_video(av_format) };
        assert_eq!(
            rust::mp_format_video(av_format),
            c,
            "AVPixelFormat {av_format}"
        );
    }
}

#[test]
fn audio_format_matches_the_c_for_every_value() {
    for av_format in enum_values() {
        // SAFETY: a pure C function.
        let c = unsafe { oracle_mp_format_audio(av_format) };
        assert_eq!(
            rust::mp_format_audio(av_format),
            c,
            "AVSampleFormat {av_format}"
        );
    }
}

#[test]
fn speakers_match_the_c_for_every_channel_count() {
    for channels in 0..=u8::MAX {
        // SAFETY: a pure C function.
        let c = unsafe { oracle_mp_format_speakers(channels) };
        assert_eq!(rust::mp_format_speakers(channels), c, "{channels} channels");
    }
}

#[test]
fn color_space_matches_the_c_for_every_combination() {
    for space in color_values() {
        for trc in color_values() {
            for primaries in color_values() {
                // SAFETY: a pure C function.
                let c = unsafe { oracle_mp_format_color_space(space, trc, primaries) };
                assert_eq!(
                    rust::mp_format_color_space(space, trc, primaries),
                    c,
                    "space {space}, trc {trc}, primaries {primaries}"
                );
            }
        }
    }
}

#[test]
fn color_range_matches_the_c_for_every_combination() {
    // The three video_range_type values, then values no caller passes.
    for force in [0u32, 1, 2, 3, u32::MAX] {
        for av_range in color_values() {
            // SAFETY: a pure C function.
            let c = unsafe { oracle_mp_format_color_range(force, av_range) };
            assert_eq!(
                rust::mp_format_color_range(force, av_range),
                c,
                "force {force}, AVColorRange {av_range}"
            );
        }
    }
}

#[test]
fn trc_matches_the_c_for_every_value() {
    for av_trc in enum_values() {
        // SAFETY: a pure C function.
        let c = unsafe { oracle_mp_format_trc(av_trc) };
        assert_eq!(rust::mp_format_trc(av_trc), c, "trc {av_trc}");
    }
}

#[test]
fn flipped_matches_the_c_around_zero_and_at_the_extremes() {
    let sizes = [i32::MIN, -7680, -2, -1, 0, 1, 2, 7680, i32::MAX];
    for linesize0 in sizes {
        for linesize1 in sizes {
            // SAFETY: a pure C function.
            let c = unsafe { oracle_mp_format_flipped(linesize0, linesize1) };
            assert_eq!(
                rust::mp_format_flipped(linesize0, linesize1),
                c,
                "line sizes {linesize0}, {linesize1}"
            );
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn audio_rate_matches_the_c_where_the_product_fits(
        rate in prop_oneof![
            4 => 0i32..=768_000,
            1 => -768_000i32..0,
            1 => Just(44_100),
            1 => Just(48_000),
        ],
        speed in prop_oneof![
            4 => 1i32..=200,
            1 => -200i32..=0,
            1 => Just(100),
        ],
    ) {
        // SAFETY: a pure C function; |rate * speed| < 2^28, no overflow.
        let c = unsafe { oracle_mp_format_audio_rate(rate, speed) };
        prop_assert_eq!(rust::mp_format_audio_rate(rate, speed), c);
    }
}

#[test]
fn sws_colorspace_matches_the_c_for_every_value() {
    for av_space in enum_values() {
        // SAFETY: a pure C function.
        let c = unsafe { oracle_mp_format_sws_colorspace(av_space) };
        assert_eq!(
            rust::mp_format_sws_colorspace(av_space),
            c,
            "AVColorSpace {av_space}"
        );
    }
}

#[test]
fn sws_range_matches_the_c_for_every_value() {
    for av_range in enum_values() {
        // SAFETY: a pure C function.
        let c = unsafe { oracle_mp_format_sws_range(av_range) };
        assert_eq!(
            rust::mp_format_sws_range(av_range),
            c,
            "AVColorRange {av_range}"
        );
    }
}

/// Every frame from two values of each field: each pair of frames is the
/// same in some fields and differs in the others.
fn scale_srcs() -> impl Iterator<Item = ScaleSrc> + Clone {
    [0, 1].into_iter().flat_map(|format| {
        [0, 1920].into_iter().flat_map(move |width| {
            [0, 1080].into_iter().flat_map(move |height| {
                [1, 5].into_iter().flat_map(move |space| {
                    [0, 1].into_iter().map(move |range| ScaleSrc {
                        format,
                        width,
                        height,
                        space,
                        range,
                    })
                })
            })
        })
    })
}

const fn oracle_src(src: ScaleSrc) -> OracleScaleSrc {
    OracleScaleSrc {
        format: src.format,
        width: src.width,
        height: src.height,
        space: src.space,
        range: src.range,
    }
}

#[test]
fn scale_matches_the_c_for_every_combination() {
    for scale_format in [0, 1, 2] {
        for frame in scale_srcs() {
            for has_scaler in [false, true] {
                for scaler in scale_srcs() {
                    // SAFETY: a pure C function, the structs by value.
                    let c = unsafe {
                        oracle_mp_format_scale(
                            scale_format,
                            oracle_src(frame),
                            has_scaler,
                            oracle_src(scaler),
                        )
                    };
                    assert_eq!(
                        rust::mp_format_scale(scale_format, frame, has_scaler, scaler),
                        c,
                        "scale format {scale_format}, frame {frame:?}, \
                         scaler {has_scaler} {scaler:?}"
                    );
                }
            }
        }
    }
}
