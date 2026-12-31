//! Tier 3: the Rust `mp_frame_pump_prepare()`, `_decode_all()` and
//! `_decoded_end()` against the original C (`frame-pump.c.h`, built as
//! `obs_c_oracle::media_frame_pump`). The pump touches the media only
//! through its host tables, so each case gives both pumps the same scripted
//! media through the same C table and compares the result and every step
//! they called, in order.

use core::mem::{offset_of, size_of};

use obs_c_oracle::media_frame_pump::{
    FRAME_PUMP_LAYOUT_LEN, FrameEnd, oracle_mp_frame_pump_decode_all,
    oracle_mp_frame_pump_decoded_end, oracle_mp_frame_pump_layout, oracle_mp_frame_pump_prepare,
};
use obs_media_playback::ffi::frame_pump::{
    MpFrameDecodeHost, MpFrameHost, mp_frame_pump_decode_all, mp_frame_pump_decoded_end,
    mp_frame_pump_prepare,
};
use obs_media_playback::frame_pump::{End, Facts, Packet};
use proptest::prelude::*;

use super::frame_pump::{Call, Script, decode_table, frame_table};

fn both_prepare(script: &Script) -> ((bool, Vec<Call>), (bool, Vec<Call>)) {
    let mut rust = script.clone();
    let table = frame_table(&mut rust);
    // SAFETY: every pointer is set and `rust` outlives the call.
    let ok = unsafe { mp_frame_pump_prepare(&raw const table) };
    let rust = (ok, rust.log);

    let mut c = script.clone();
    let table = frame_table(&mut c);
    // SAFETY: the same table; the oracle's layout matches (see below).
    let ok = unsafe { oracle_mp_frame_pump_prepare((&raw const table).cast()) };
    (rust, (ok, c.log))
}

fn both_decode_all(script: &Script) -> ((bool, Vec<Call>), (bool, Vec<Call>)) {
    let mut rust = script.clone();
    let table = decode_table(&mut rust);
    // SAFETY: every pointer is set and `rust` outlives the call.
    let ok = unsafe { mp_frame_pump_decode_all(&raw const table) };
    let rust = (ok, rust.log);

    let mut c = script.clone();
    let table = decode_table(&mut c);
    // SAFETY: the same table; the oracle's layout matches (see below).
    let ok = unsafe { oracle_mp_frame_pump_decode_all((&raw const table).cast()) };
    (rust, (ok, c.log))
}

#[test]
fn the_structs_have_the_c_layout() {
    let mut c = [0usize; FRAME_PUMP_LAYOUT_LEN];
    // SAFETY: writes FRAME_PUMP_LAYOUT_LEN values.
    unsafe { oracle_mp_frame_pump_layout(&raw mut c) };
    let ours = [
        size_of::<Facts>(),
        offset_of!(Facts, has_video),
        offset_of!(Facts, has_audio),
        offset_of!(Facts, is_local_file),
        offset_of!(Facts, has_video_cb),
        size_of::<End>(),
        offset_of!(End, present),
        offset_of!(End, timestamp),
        offset_of!(End, duration),
        size_of::<MpFrameHost>(),
        offset_of!(MpFrameHost, opaque),
        offset_of!(MpFrameHost, facts),
        offset_of!(MpFrameHost, seeking_paused),
        offset_of!(MpFrameHost, ready),
        offset_of!(MpFrameHost, eof),
        offset_of!(MpFrameHost, set_eof),
        offset_of!(MpFrameHost, next_packet),
        offset_of!(MpFrameHost, clear_frame),
        offset_of!(MpFrameHost, video_ready),
        offset_of!(MpFrameHost, clear_scaled),
        offset_of!(MpFrameHost, decode_video),
        offset_of!(MpFrameHost, decode_audio),
        offset_of!(MpFrameHost, seek_exact),
        offset_of!(MpFrameHost, drop_video),
        offset_of!(MpFrameHost, drop_audio),
        offset_of!(MpFrameHost, clear_seek_exact),
        offset_of!(MpFrameHost, check_scaling),
        offset_of!(MpFrameHost, scale_pending),
        offset_of!(MpFrameHost, keyed),
        offset_of!(MpFrameHost, scale),
        size_of::<MpFrameDecodeHost>(),
        offset_of!(MpFrameDecodeHost, opaque),
        offset_of!(MpFrameDecodeHost, facts),
        offset_of!(MpFrameDecodeHost, begin),
        offset_of!(MpFrameDecodeHost, reset),
        offset_of!(MpFrameDecodeHost, eof),
        offset_of!(MpFrameDecodeHost, next_video),
        offset_of!(MpFrameDecodeHost, next_audio),
        offset_of!(MpFrameDecodeHost, prepare),
        offset_of!(MpFrameDecodeHost, last_video),
        offset_of!(MpFrameDecodeHost, last_audio),
        offset_of!(MpFrameDecodeHost, raise_duration),
        offset_of!(MpFrameDecodeHost, free),
    ];
    assert_eq!(ours, c);
}

#[test]
fn a_paused_seek_to_the_end_matches_the_c() {
    let script = Script {
        facts: Facts {
            has_video: true,
            has_audio: true,
            is_local_file: false,
            has_video_cb: true,
        },
        seeking_paused: true,
        readies: [false, false, false].into(),
        packets: [Packet::Read, Packet::End].into(),
        seek_exacts: [true].into(),
        scale_pendings: [true].into(),
        keyeds: [true].into(),
        ..Script::default()
    };
    let (rust, c) = both_prepare(&script);
    assert_eq!(rust, c);
    assert!(c.1.contains(&Call::DropAudio));
    assert!(c.1.contains(&Call::Scale));
}

fn packet() -> impl Strategy<Value = Packet> {
    prop_oneof![
        6 => Just(Packet::Read),
        2 => Just(Packet::End),
        1 => Just(Packet::Error),
    ]
}

fn facts() -> impl Strategy<Value = Facts> {
    any::<[bool; 4]>().prop_map(|b| Facts {
        has_video: b[0],
        has_audio: b[1],
        is_local_file: b[2],
        has_video_cb: b[3],
    })
}

/// A stream end in nanoseconds; timestamp + duration stays in range, as the
/// C adds them without a check.
fn end() -> impl Strategy<Value = End> {
    (
        any::<bool>(),
        -(1_i64 << 60)..(1_i64 << 60),
        -(1_i64 << 60)..(1_i64 << 60),
    )
        .prop_map(|(present, timestamp, duration)| End {
            present,
            timestamp,
            duration,
        })
}

/// Answers that mostly succeed, so the sessions get past the first round.
fn mostly(n: usize) -> impl Strategy<Value = Vec<bool>> {
    prop::collection::vec(prop::bool::weighted(0.9), 0..n)
}

fn bools(n: usize) -> impl Strategy<Value = Vec<bool>> {
    prop::collection::vec(any::<bool>(), 0..n)
}

/// A scripted media: its facts, then the answers of each step in order.
fn script() -> impl Strategy<Value = Script> {
    (
        (facts(), any::<bool>()),
        (
            prop::collection::vec(prop::bool::weighted(0.2), 0..30),
            bools(30),
            prop::collection::vec(packet(), 0..30),
        ),
        (bools(30), mostly(60), bools(30)),
        (mostly(4), bools(4), bools(4)),
        (
            prop::collection::vec(prop::bool::weighted(0.2), 0..30),
            mostly(30),
        ),
        (end(), end()),
    )
        .prop_map(
            |(
                (facts, seeking_paused),
                (readies, eofs, packets),
                (video_readies, decodes, seek_exacts),
                (check_scalings, scale_pendings, keyeds),
                (ends, prepares),
                (last_video, last_audio),
            )| Script {
                facts,
                seeking_paused,
                readies: readies.into(),
                eofs: eofs.into(),
                packets: packets.into(),
                video_readies: video_readies.into(),
                decodes: decodes.into(),
                seek_exacts: seek_exacts.into(),
                check_scalings: check_scalings.into(),
                scale_pendings: scale_pendings.into(),
                keyeds: keyeds.into(),
                ends: ends.into(),
                prepares: prepares.into(),
                last_video,
                last_audio,
                log: Vec::new(),
            },
        )
}

fn c_end(e: End) -> FrameEnd {
    FrameEnd {
        present: e.present,
        timestamp: e.timestamp,
        duration: e.duration,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn prepare_matches_the_c(script in script()) {
        let (rust, c) = both_prepare(&script);
        prop_assert_eq!(rust, c);
    }

    #[test]
    fn the_full_decode_matches_the_c(script in script()) {
        let (rust, c) = both_decode_all(&script);
        prop_assert_eq!(rust, c);
    }

    #[test]
    fn the_decoded_end_matches_the_c(video in end(), audio in end()) {
        // SAFETY: a pure function of two values.
        let theirs = unsafe {
            oracle_mp_frame_pump_decoded_end(c_end(video), c_end(audio))
        };
        prop_assert_eq!(mp_frame_pump_decoded_end(video, audio), theirs);
    }
}
