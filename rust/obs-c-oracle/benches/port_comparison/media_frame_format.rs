//! `shared/media-playback/media-playback/frame-format.c.h`: the frame
//! description of the media thread for one second of 60 fps HDR video with
//! 48 kHz audio in 1024 sample frames, as `mp_media_next_video()` and
//! `mp_media_next_audio()` do it per frame, with the scaler decision of
//! `mp_media_check_scaling()` for each video frame.

use criterion::Criterion;
use obs_c_oracle::media_frame_format::{
    OracleScaleSrc, oracle_mp_format_audio, oracle_mp_format_audio_rate,
    oracle_mp_format_color_range, oracle_mp_format_color_space, oracle_mp_format_flipped,
    oracle_mp_format_scale, oracle_mp_format_speakers, oracle_mp_format_sws_colorspace,
    oracle_mp_format_sws_range, oracle_mp_format_trc, oracle_mp_format_video,
};
use obs_media_playback::ffi::frame_format as rust;
use obs_media_playback::frame_format::ScaleSrc;
use std::hint::black_box;

const VIDEO_FRAMES: usize = 60;
const AUDIO_FRAMES: usize = 47;

// AV_PIX_FMT_P010LE, AVCOL_SPC_BT2020_NCL, AVCOL_TRC_SMPTE2084,
// AVCOL_PRI_BT2020, AVCOL_RANGE_MPEG, AV_SAMPLE_FMT_FLTP.
const P010: i32 = 158;
const BT2020_NCL: i32 = 9;
const PQ: i32 = 16;
const BT2020: i32 = 9;
const MPEG: i32 = 1;
const FLTP: i32 = 8;

/// The frame and the scaler built for it: P010 needs no scaler, so the
/// decision runs on an AV_PIX_FMT_YUV420P12LE frame (123) the scaler keeps.
const SCALED: ScaleSrc = ScaleSrc {
    format: 123,
    width: 3840,
    height: 2160,
    space: 9,
    range: 0,
};
const I420: i32 = 0;

/// `frame-format.h` of one side.
struct Side {
    video: fn(i32) -> u32,
    audio: fn(i32) -> u32,
    speakers: fn(u8) -> u32,
    color_space: fn(i32, i32, i32) -> u32,
    color_range: fn(u32, i32) -> u32,
    trc: fn(i32) -> u32,
    flipped: fn(i32, i32) -> bool,
    audio_rate: fn(i32, i32) -> u32,
    sws_colorspace: fn(i32) -> i32,
    sws_range: fn(i32) -> i32,
    scale: fn(i32, ScaleSrc, bool, ScaleSrc) -> u32,
}

fn second(side: &Side) -> u32 {
    let mut sum = 0u32;
    for _ in 0..VIDEO_FRAMES {
        sum = sum.wrapping_add((side.video)(black_box(P010)));
        sum = sum.wrapping_add((side.color_space)(
            black_box(BT2020_NCL),
            black_box(PQ),
            black_box(BT2020),
        ));
        sum = sum.wrapping_add((side.color_range)(black_box(0), black_box(MPEG)));
        sum = sum.wrapping_add((side.trc)(black_box(PQ)));
        sum = sum.wrapping_add(u32::from((side.flipped)(black_box(7680), black_box(7680))));
        let frame = ScaleSrc {
            space: (side.sws_colorspace)(black_box(BT2020_NCL)),
            range: (side.sws_range)(black_box(MPEG)),
            ..black_box(SCALED)
        };
        sum = sum.wrapping_add((side.scale)(
            black_box(I420),
            frame,
            true,
            black_box(SCALED),
        ));
    }
    for _ in 0..AUDIO_FRAMES {
        sum = sum.wrapping_add((side.audio_rate)(black_box(48_000), black_box(100)));
        sum = sum.wrapping_add((side.speakers)(black_box(2)));
        sum = sum.wrapping_add((side.audio)(black_box(FLTP)));
    }
    sum
}

const fn oracle(src: ScaleSrc) -> OracleScaleSrc {
    OracleScaleSrc {
        format: src.format,
        width: src.width,
        height: src.height,
        space: src.space,
        range: src.range,
    }
}

pub fn benchmarks(criterion: &mut Criterion) {
    let ported = Side {
        video: |f| rust::mp_format_video(f),
        audio: |f| rust::mp_format_audio(f),
        speakers: |c| rust::mp_format_speakers(c),
        color_space: |s, t, p| rust::mp_format_color_space(s, t, p),
        color_range: |force, r| rust::mp_format_color_range(force, r),
        trc: |t| rust::mp_format_trc(t),
        flipped: |a, b| rust::mp_format_flipped(a, b),
        audio_rate: |r, s| rust::mp_format_audio_rate(r, s),
        sws_colorspace: |s| rust::mp_format_sws_colorspace(s),
        sws_range: |r| rust::mp_format_sws_range(r),
        scale: |f, frame, has, scaler| rust::mp_format_scale(f, frame, has, scaler),
    };
    let original = Side {
        // SAFETY: a pure C function.
        video: |f| unsafe { oracle_mp_format_video(f) },
        // SAFETY: a pure C function.
        audio: |f| unsafe { oracle_mp_format_audio(f) },
        // SAFETY: a pure C function.
        speakers: |c| unsafe { oracle_mp_format_speakers(c) },
        // SAFETY: a pure C function.
        color_space: |s, t, p| unsafe { oracle_mp_format_color_space(s, t, p) },
        // SAFETY: a pure C function.
        color_range: |force, r| unsafe { oracle_mp_format_color_range(force, r) },
        // SAFETY: a pure C function.
        trc: |t| unsafe { oracle_mp_format_trc(t) },
        // SAFETY: a pure C function.
        flipped: |a, b| unsafe { oracle_mp_format_flipped(a, b) },
        // SAFETY: a pure C function.
        audio_rate: |r, s| unsafe { oracle_mp_format_audio_rate(r, s) },
        // SAFETY: a pure C function.
        sws_colorspace: |s| unsafe { oracle_mp_format_sws_colorspace(s) },
        // SAFETY: a pure C function.
        sws_range: |r| unsafe { oracle_mp_format_sws_range(r) },
        // SAFETY: a pure C function, the structs by value.
        scale: |f, frame, has, scaler| unsafe {
            oracle_mp_format_scale(f, oracle(frame), has, oracle(scaler))
        },
    };
    super::pair(
        criterion,
        "media_frame_format/60fps_second",
        || second(&ported),
        || second(&original),
    );
}
