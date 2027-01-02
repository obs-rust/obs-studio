//! Tier 3: the Rust FFmpeg glue (`mp_glue_next_packet()`,
//! `mp_glue_check_scaling()`, `mp_glue_measure_duration()` and
//! `mp_glue_interrupt()`) against the original C (`media-glue.c.h`, built as
//! `obs_c_oracle::media_media_glue`). Both touch the media only through
//! their host tables, so each case gives both the same scripted media
//! through the same C table and compares the result and every step they
//! called, in order.

use core::mem::{offset_of, size_of};

use obs_c_oracle::media_media_glue::{
    MEDIA_GLUE_LAYOUT_LEN, oracle_mp_glue_check_scaling, oracle_mp_glue_interrupt,
    oracle_mp_glue_measure_duration, oracle_mp_glue_next_packet, oracle_mp_media_glue_layout,
};
use obs_media_playback::ffi::media_glue::{
    MpInterruptHost, MpMeasureHost, MpPacketHost, MpScaleHost, mp_glue_check_scaling,
    mp_glue_interrupt, mp_glue_measure_duration, mp_glue_next_packet,
};
use obs_media_playback::frame_format::ScaleSrc;
use obs_media_playback::media_glue::{
    AVERROR_EOF, AVERROR_EXIT, MAX_MEASURE_BYTES, MeasureFacts, MeasurePacket, PacketRead,
    PacketStreams, ScaleFacts,
};
use proptest::prelude::*;

use super::media_glue::{Call, Script, interrupt_table, measure_table, packet_table, scale_table};

/// Runs `rust` and `c` on two copies of `script`, each through the C table
/// `table` builds: their results and call logs.
fn both<T, R>(
    script: &Script,
    table: fn(&mut Script) -> T,
    rust: unsafe extern "C" fn(*const T) -> R,
    c: unsafe extern "C" fn(*const core::ffi::c_void) -> R,
) -> ((R, Vec<Call>), (R, Vec<Call>)) {
    let mut r = script.clone();
    let t = table(&mut r);
    // SAFETY: every pointer is set and `r` outlives the call.
    let rr = unsafe { rust(&raw const t) };

    let mut o = script.clone();
    let t = table(&mut o);
    // SAFETY: the same table; the oracle's layout matches (see below).
    let cr = unsafe { c((&raw const t).cast()) };
    ((rr, r.log), (cr, o.log))
}

#[test]
fn the_structs_have_the_c_layout() {
    let mut c = [0usize; MEDIA_GLUE_LAYOUT_LEN];
    // SAFETY: writes MEDIA_GLUE_LAYOUT_LEN values.
    unsafe { oracle_mp_media_glue_layout(&raw mut c) };
    let ours = [
        size_of::<PacketStreams>(),
        offset_of!(PacketStreams, has_audio),
        offset_of!(PacketStreams, audio_index),
        offset_of!(PacketStreams, has_video),
        offset_of!(PacketStreams, video_index),
        size_of::<PacketRead>(),
        offset_of!(PacketRead, stream_index),
        offset_of!(PacketRead, size),
        size_of::<MpPacketHost>(),
        offset_of!(MpPacketHost, opaque),
        offset_of!(MpPacketHost, pool_take),
        offset_of!(MpPacketHost, alloc),
        offset_of!(MpPacketHost, read),
        offset_of!(MpPacketHost, log_read_failed),
        offset_of!(MpPacketHost, pool_put),
        offset_of!(MpPacketHost, streams),
        offset_of!(MpPacketHost, packet),
        offset_of!(MpPacketHost, push_audio),
        offset_of!(MpPacketHost, push_video),
        size_of::<ScaleFacts>(),
        offset_of!(ScaleFacts, scale_format),
        offset_of!(ScaleFacts, frame),
        offset_of!(ScaleFacts, has_scaler),
        offset_of!(ScaleFacts, scaler),
        size_of::<MpScaleHost>(),
        offset_of!(MpScaleHost, opaque),
        offset_of!(MpScaleHost, facts),
        offset_of!(MpScaleHost, free_scaler),
        offset_of!(MpScaleHost, set_details),
        offset_of!(MpScaleHost, keep_color),
        offset_of!(MpScaleHost, get_scaler),
        offset_of!(MpScaleHost, log_no_scaler),
        offset_of!(MpScaleHost, alloc_picture),
        offset_of!(MpScaleHost, log_no_picture),
        offset_of!(MpScaleHost, keep_source),
        size_of::<MeasureFacts>(),
        offset_of!(MeasureFacts, video_index),
        offset_of!(MeasureFacts, audio_index),
        offset_of!(MeasureFacts, rate_num),
        offset_of!(MeasureFacts, rate_den),
        offset_of!(MeasureFacts, start_time),
        size_of::<MeasurePacket>(),
        offset_of!(MeasurePacket, stream_index),
        offset_of!(MeasurePacket, nb_streams),
        offset_of!(MeasurePacket, pts),
        offset_of!(MeasurePacket, dts),
        offset_of!(MeasurePacket, duration),
        size_of::<MpMeasureHost>(),
        offset_of!(MpMeasureHost, opaque),
        offset_of!(MpMeasureHost, facts),
        offset_of!(MpMeasureHost, open),
        offset_of!(MpMeasureHost, alloc_packet),
        offset_of!(MpMeasureHost, read),
        offset_of!(MpMeasureHost, packet),
        offset_of!(MpMeasureHost, frame_ticks),
        offset_of!(MpMeasureHost, to_us),
        offset_of!(MpMeasureHost, unref),
        offset_of!(MpMeasureHost, position),
        offset_of!(MpMeasureHost, close),
        offset_of!(MpMeasureHost, lock_measured),
        offset_of!(MpMeasureHost, store_unlock),
        size_of::<MpInterruptHost>(),
        offset_of!(MpInterruptHost, opaque),
        offset_of!(MpInterruptHost, now),
        offset_of!(MpInterruptHost, last_poll),
        offset_of!(MpInterruptHost, interrupted),
        offset_of!(MpInterruptHost, set_last_poll),
    ];
    assert_eq!(ours, c);
}

#[test]
fn a_failed_read_matches_the_c() {
    let script = Script {
        read_ret: -110,
        ..Script::default()
    };
    let (rust, c) = both(
        &script,
        packet_table,
        mp_glue_next_packet,
        oracle_mp_glue_next_packet,
    );
    assert_eq!(rust, c);
    assert!(c.1.contains(&Call::LogReadFailed(-110)));
}

#[test]
fn a_measured_file_matches_the_c() {
    let script = Script {
        packets: vec![
            MeasurePacket {
                stream_index: 0,
                nb_streams: 2,
                pts: 10,
                dts: 10,
                duration: 0,
            },
            MeasurePacket {
                stream_index: 1,
                nb_streams: 2,
                pts: 900,
                dts: 900,
                duration: 50,
            },
        ],
        ..Script::default()
    };
    let (rust, c) = both(
        &script,
        measure_table,
        mp_glue_measure_duration,
        oracle_mp_glue_measure_duration,
    );
    assert_eq!(rust, c);
}

/// A stream index: mostly one of the media's two, sometimes another.
fn index() -> impl Strategy<Value = i32> {
    prop_oneof![4 => 0..2_i32, 1 => -1..4_i32]
}

/// A timestamp: mostly small, sometimes unknown (`AV_NOPTS_VALUE`). The C
/// adds and subtracts them as signed values, so no extreme ones.
fn ts() -> impl Strategy<Value = i64> {
    prop_oneof![
        6 => -1000..100_000_i64,
        1 => Just(i64::MIN),
        1 => -(1_i64 << 40)..(1_i64 << 40),
    ]
}

fn scale_src() -> impl Strategy<Value = ScaleSrc> {
    (0..3_i32, 1..3_i32, 1..3_i32, 0..3_i32, 0..2_i32).prop_map(
        |(format, width, height, space, range)| ScaleSrc {
            format,
            width,
            height,
            space,
            range,
        },
    )
}

fn measure_packet() -> impl Strategy<Value = MeasurePacket> {
    (index(), 0..4_i32, ts(), ts(), ts()).prop_map(
        |(stream_index, nb_streams, pts, dts, duration)| MeasurePacket {
            stream_index,
            nb_streams,
            pts,
            dts,
            duration,
        },
    )
}

fn script() -> BoxedStrategy<Script> {
    (
        (
            any::<bool>(),
            prop_oneof![
                3 => 0..100_i32,
                1 => Just(AVERROR_EOF),
                1 => Just(AVERROR_EXIT),
                1 => -200..0_i32
            ],
            (any::<bool>(), index(), any::<bool>(), index()),
            (index(), 0..3_i32),
        ),
        (
            (0..3_i32, scale_src(), any::<bool>(), scale_src()),
            any::<bool>(),
            any::<bool>(),
        ),
        (
            (
                index(),
                index(),
                -1..3_i32,
                -1..3_i32,
                -1_000_000..1_000_000_i64,
            ),
            prop::bool::weighted(0.9),
            prop::bool::weighted(0.9),
            prop::collection::vec(measure_packet(), 0..12),
            prop_oneof![3 => 0..1000_i64, 1 => Just(MAX_MEASURE_BYTES / 3)],
            -10..5000_i64,
            -1_000_000..1_000_000_i64,
        ),
        (
            any::<u64>(),
            prop_oneof![3 => 0..60_000_000_u64, 1 => any::<u64>()],
            any::<bool>(),
        ),
    )
        .prop_map(
            |(
                (
                    pooled,
                    read_ret,
                    (has_audio, audio_index, has_video, video_index),
                    (stream_index, size),
                ),
                ((scale_format, frame, has_scaler, scaler), scaler_built, picture_allocated),
                (
                    (video_index_m, audio_index_m, rate_num, rate_den, start_time),
                    opened,
                    packet_allocated,
                    packets,
                    packet_bytes,
                    frame_ticks,
                    measured,
                ),
                (now, gap, interrupted),
            )| Script {
                pooled,
                read_ret,
                streams: PacketStreams {
                    has_audio,
                    audio_index,
                    has_video,
                    video_index,
                },
                packet: PacketRead { stream_index, size },
                scale: ScaleFacts {
                    scale_format,
                    frame,
                    has_scaler,
                    scaler,
                },
                scaler_built,
                picture_allocated,
                measure: MeasureFacts {
                    video_index: video_index_m,
                    audio_index: audio_index_m,
                    rate_num,
                    rate_den,
                    start_time,
                },
                opened,
                packet_allocated,
                packets,
                packet_bytes,
                frame_ticks,
                measured,
                now,
                last_poll: now.wrapping_sub(gap),
                interrupted,
                read_count: 0,
                log: Vec::new(),
            },
        )
        .boxed()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn the_packet_read_matches_the_c(script in script()) {
        let (rust, c) = both(&script, packet_table, mp_glue_next_packet, oracle_mp_glue_next_packet);
        prop_assert_eq!(rust, c);
    }

    #[test]
    fn the_scaler_check_matches_the_c(script in script()) {
        let (rust, c) = both(&script, scale_table, mp_glue_check_scaling, oracle_mp_glue_check_scaling);
        prop_assert_eq!(rust, c);
    }

    #[test]
    fn the_duration_measurement_matches_the_c(script in script()) {
        let (rust, c) = both(
            &script,
            measure_table,
            mp_glue_measure_duration,
            oracle_mp_glue_measure_duration,
        );
        prop_assert_eq!(rust, c);
    }

    #[test]
    fn the_interrupt_throttle_matches_the_c(script in script()) {
        let (rust, c) = both(&script, interrupt_table, mp_glue_interrupt, oracle_mp_glue_interrupt);
        prop_assert_eq!(rust, c);
    }
}
