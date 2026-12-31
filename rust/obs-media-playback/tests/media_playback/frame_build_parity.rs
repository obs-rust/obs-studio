//! Tier 3: the Rust `mp_frame_build_audio()`, `_video()` and `_planes()`
//! against the original C (`frame-build.c.h`, built as
//! `obs_c_oracle::media_frame_build`). The build touches the media only
//! through its host tables, so each case gives both builds the same scripted
//! media through the same C table and compares every step they called, with
//! the frames they built, in order.

use core::mem::{offset_of, size_of};

use obs_c_oracle::media_frame_build::{
    FRAME_BUILD_LAYOUT_LEN, oracle_mp_frame_build_audio, oracle_mp_frame_build_layout,
    oracle_mp_frame_build_planes_into, oracle_mp_frame_build_video,
};
use obs_media_playback::ffi::frame_build::{
    MpBuildAudioHost, MpBuildVideoHost, mp_frame_build_audio, mp_frame_build_planes,
    mp_frame_build_video,
};
use obs_media_playback::frame_build::{
    Audio, AudioFacts, AudioFrame, Clock, Fields, MAX_PLANES, Planes, SrcPlanes, Target,
    VideoFacts, VideoFrame,
};
use obs_media_playback::frame_format::{av, obs};
use proptest::prelude::*;

use super::frame_build::{AudioInput, Call, Media, VideoInput, addr, audio_table, video_table};

fn both_audio(media: &Media) -> (Vec<Call>, Vec<Call>) {
    let mut rust = media.clone();
    let table = audio_table(&mut rust);
    // SAFETY: every pointer is set and `rust` outlives the call.
    unsafe { mp_frame_build_audio(&raw const table) };

    let mut c = media.clone();
    let table = audio_table(&mut c);
    // SAFETY: the same table; the oracle's layout matches (see below).
    unsafe { oracle_mp_frame_build_audio((&raw const table).cast()) };
    (rust.log, c.log)
}

fn both_video(media: &Media, preload: bool) -> (Vec<Call>, Vec<Call>) {
    let mut rust = media.clone();
    let table = video_table(&mut rust);
    // SAFETY: every pointer is set and `rust` outlives the call.
    unsafe { mp_frame_build_video(&raw const table, preload) };

    let mut c = media.clone();
    let table = video_table(&mut c);
    // SAFETY: the same table; the oracle's layout matches (see below).
    unsafe { oracle_mp_frame_build_video((&raw const table).cast(), preload) };
    (rust.log, c.log)
}

fn both_planes(src: &SrcPlanes, count: usize, height: i32) -> (Planes, Planes) {
    // SAFETY: `src` is a valid struct for the call.
    let rust = unsafe { mp_frame_build_planes(src, count, height) };
    let mut c = Planes::default();
    // SAFETY: the same struct in, a struct of the C layout out.
    unsafe {
        oracle_mp_frame_build_planes_into(
            core::ptr::from_ref(src).cast(),
            count,
            height,
            (&raw mut c).cast(),
        );
    };
    (rust, c)
}

#[test]
fn the_structs_have_the_c_layout() {
    let mut c = [0usize; FRAME_BUILD_LAYOUT_LEN];
    // SAFETY: writes FRAME_BUILD_LAYOUT_LEN values.
    unsafe { oracle_mp_frame_build_layout(&raw mut c) };
    let ours = [
        size_of::<Clock>(),
        offset_of!(Clock, full_decode),
        offset_of!(Clock, next_pts_ns),
        offset_of!(Clock, base_ts),
        offset_of!(Clock, start_ts),
        offset_of!(Clock, play_sys_ts),
        offset_of!(Clock, base_sys_ts),
        size_of::<SrcPlanes>(),
        offset_of!(SrcPlanes, data),
        offset_of!(SrcPlanes, linesize),
        size_of::<Planes>(),
        offset_of!(Planes, data),
        offset_of!(Planes, linesize),
        offset_of!(Planes, flip),
        size_of::<AudioFacts>(),
        offset_of!(AudioFacts, clock),
        offset_of!(AudioFacts, frame_ready),
        offset_of!(AudioFacts, frame_pts),
        offset_of!(AudioFacts, has_cb),
        offset_of!(AudioFacts, speed),
        size_of::<AudioFrame>(),
        offset_of!(AudioFrame, data),
        offset_of!(AudioFrame, sample_rate),
        offset_of!(AudioFrame, channels),
        offset_of!(AudioFrame, format),
        offset_of!(AudioFrame, nb_samples),
        size_of::<Audio>(),
        offset_of!(Audio, data),
        offset_of!(Audio, frames),
        offset_of!(Audio, speakers),
        offset_of!(Audio, format),
        offset_of!(Audio, samples_per_sec),
        offset_of!(Audio, timestamp),
        size_of::<MpBuildAudioHost>(),
        offset_of!(MpBuildAudioHost, opaque),
        offset_of!(MpBuildAudioHost, facts),
        offset_of!(MpBuildAudioHost, clear_ready),
        offset_of!(MpBuildAudioHost, frame),
        offset_of!(MpBuildAudioHost, send),
        size_of::<VideoFacts>(),
        offset_of!(VideoFacts, clock),
        offset_of!(VideoFacts, frame_ready),
        offset_of!(VideoFacts, frame_pts),
        offset_of!(VideoFacts, output_pts),
        offset_of!(VideoFacts, has_cb),
        offset_of!(VideoFacts, has_seek_cb),
        offset_of!(VideoFacts, request_preload),
        offset_of!(VideoFacts, seek_next_ts),
        offset_of!(VideoFacts, has_scaler),
        offset_of!(VideoFacts, is_local_file),
        offset_of!(VideoFacts, is_linear_alpha),
        offset_of!(VideoFacts, got_first_keyframe),
        offset_of!(VideoFacts, force_range),
        offset_of!(VideoFacts, scale_format),
        offset_of!(VideoFacts, cur_format),
        offset_of!(VideoFacts, cur_space),
        offset_of!(VideoFacts, cur_range),
        offset_of!(VideoFacts, max_luminance),
        size_of::<VideoFrame>(),
        offset_of!(VideoFrame, planes),
        offset_of!(VideoFrame, width),
        offset_of!(VideoFrame, height),
        offset_of!(VideoFrame, colorspace),
        offset_of!(VideoFrame, color_trc),
        offset_of!(VideoFrame, color_primaries),
        offset_of!(VideoFrame, color_range),
        size_of::<Fields>(),
        offset_of!(Fields, timestamp),
        offset_of!(Fields, width),
        offset_of!(Fields, height),
        offset_of!(Fields, max_luminance),
        offset_of!(Fields, flip),
        offset_of!(Fields, linear_alpha),
        offset_of!(Fields, trc),
        size_of::<MpBuildVideoHost>(),
        offset_of!(MpBuildVideoHost, opaque),
        offset_of!(MpBuildVideoHost, facts),
        offset_of!(MpBuildVideoHost, clear_ready),
        offset_of!(MpBuildVideoHost, frame),
        offset_of!(MpBuildVideoHost, set_output),
        offset_of!(MpBuildVideoHost, clear_scaled),
        offset_of!(MpBuildVideoHost, log_zero_size),
        offset_of!(MpBuildVideoHost, scale),
        offset_of!(MpBuildVideoHost, scaled),
        offset_of!(MpBuildVideoHost, set_planes),
        offset_of!(MpBuildVideoHost, set_color),
        offset_of!(MpBuildVideoHost, clear_format),
        offset_of!(MpBuildVideoHost, set_fields),
        offset_of!(MpBuildVideoHost, is_keyframe),
        offset_of!(MpBuildVideoHost, set_keyed),
        offset_of!(MpBuildVideoHost, send),
        size_of::<Target>(),
        size_of::<u32>(),
    ];
    assert_eq!(ours, c);
}

#[test]
fn a_flipped_network_preload_after_a_seek_matches_the_c() {
    let mut planes = SrcPlanes::default();
    planes.data[0] = addr(0x100_0000);
    planes.linesize[0] = -5120;
    let media = Media {
        video: VideoInput {
            frame_ready: true,
            seek_next_ts: true,
            has_seek_cb: true,
            scale_format: av::PIX_FMT_BGRA,
            planes,
            width: 1280,
            height: 720,
            ..VideoInput::default()
        },
        color_ok: true,
        keyframe: true,
        ..Media::default()
    };
    let (rust, c) = both_video(&media, true);
    assert_eq!(rust, c);
    assert_eq!(c.last(), Some(&Call::Send(Target::Seek)));
}

fn clock() -> BoxedStrategy<Clock> {
    (
        any::<bool>(),
        -(1_i64 << 40)..(1_i64 << 40),
        any::<[i32; 4]>(),
    )
        .prop_map(|(full_decode, next_pts_ns, t)| Clock {
            full_decode,
            next_pts_ns,
            base_ts: t[0].into(),
            start_ts: t[1].into(),
            play_sys_ts: t[2].into(),
            base_sys_ts: t[3].into(),
        })
        .boxed()
}

/// Fake plane addresses, never null (the C moves the first one with pointer
/// arithmetic): the build only moves them.
fn data() -> BoxedStrategy<[*mut u8; MAX_PLANES]> {
    prop::array::uniform8(0x1000_usize..0x1000_0000)
        .prop_map(|a| a.map(addr))
        .boxed()
}

fn linesizes() -> BoxedStrategy<[i32; MAX_PLANES]> {
    prop::array::uniform8(prop_oneof![
        3 => Just(0),
        6 => -8192..8192,
        1 => any::<i32>(),
    ])
    .boxed()
}

fn src_planes() -> BoxedStrategy<SrcPlanes> {
    (data(), linesizes())
        .prop_map(|(data, linesize)| SrcPlanes { data, linesize })
        .boxed()
}

fn audio_input() -> BoxedStrategy<AudioInput> {
    (
        clock(),
        any::<bool>(),
        -(1_i64 << 40)..(1_i64 << 40),
        any::<bool>(),
        // The C multiplies rate and speed as ints: keep the product in range.
        prop_oneof![Just(100), 1..400],
        data(),
        (
            prop_oneof![Just(48_000), 0..200_000],
            -1..10,
            -2..12,
            any::<i32>(),
        ),
    )
        .prop_map(
            |(clock, frame_ready, frame_pts, has_cb, speed, data, (rate, ch, fmt, n))| AudioInput {
                clock,
                frame_ready,
                frame_pts,
                has_cb,
                speed,
                data,
                sample_rate: rate,
                channels: ch,
                format: fmt,
                nb_samples: n,
            },
        )
        .boxed()
}

fn av_format() -> impl Strategy<Value = i32> {
    prop_oneof![
        Just(av::PIX_FMT_NONE),
        Just(av::PIX_FMT_YUV420P),
        Just(av::PIX_FMT_NV12),
        Just(av::PIX_FMT_BGRA),
        Just(av::PIX_FMT_P010LE),
        -1..200,
    ]
}

fn video_input() -> BoxedStrategy<VideoInput> {
    (
        (
            clock(),
            any::<bool>(),
            -(1_i64 << 40)..(1_i64 << 40),
            -(1_i64 << 40)..(1_i64 << 40),
        ),
        any::<[bool; 9]>(),
        (
            0_u32..4,
            av_format(),
            0_u32..20,
            0_u32..6,
            0_u32..3,
            any::<u16>(),
        ),
        src_planes(),
        (
            prop_oneof![Just(0), 1..4096, any::<i32>()],
            prop_oneof![Just(0), 1..4096, any::<i32>()],
        ),
        (0..12, 0..20, 0..12, 0..3),
    )
        .prop_map(
            |(
                (clock, frame_ready, frame_pts, output_pts),
                b,
                (force_range, scale_format, cur_format, cur_space, cur_range, max_luminance),
                planes,
                (width, height),
                (colorspace, color_trc, color_primaries, color_range),
            )| VideoInput {
                clock,
                frame_ready,
                frame_pts,
                output_pts,
                has_cb: b[0],
                has_seek_cb: b[1],
                request_preload: b[2],
                seek_next_ts: b[3],
                has_scaler: b[4],
                is_local_file: b[5],
                is_linear_alpha: b[6],
                got_first_keyframe: b[7],
                force_range: if b[8] {
                    obs::VIDEO_RANGE_DEFAULT
                } else {
                    force_range
                },
                scale_format,
                cur_format,
                cur_space,
                cur_range,
                max_luminance,
                planes,
                width,
                height,
                colorspace,
                color_trc,
                color_primaries,
                color_range,
            },
        )
        .boxed()
}

fn media() -> BoxedStrategy<Media> {
    (
        audio_input(),
        video_input(),
        any::<[bool; 3]>(),
        src_planes(),
    )
        .prop_map(|(audio, video, b, scaled)| Media {
            audio,
            video,
            scale_ok: b[0],
            scaled,
            color_ok: b[1],
            keyframe: b[2],
            log: Vec::new(),
        })
        .boxed()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn the_audio_build_matches_the_c(media in media()) {
        let (rust, c) = both_audio(&media);
        prop_assert_eq!(rust, c);
    }

    #[test]
    fn the_video_build_matches_the_c(media in media(), preload in any::<bool>()) {
        let (rust, c) = both_video(&media, preload);
        prop_assert_eq!(rust, c);
    }

    #[test]
    fn the_planes_match_the_c(
        src in src_planes(),
        count in 1_usize..=MAX_PLANES,
        height in prop_oneof![1..4096, any::<i32>()],
    ) {
        let (rust, c) = both_planes(&src, count, height);
        prop_assert_eq!(rust, c);
    }
}
