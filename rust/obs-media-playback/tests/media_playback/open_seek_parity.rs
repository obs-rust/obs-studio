//! Tier 3: the Rust `mp_open_seek_open()` and `mp_open_seek_seek()` against
//! the original C (`open-seek.c.h`, built as `obs_c_oracle::media_open_seek`).
//! Both touch the media only through their host tables, so each case gives
//! both the same scripted media through the same C table and compares the
//! result and every step they called, in order.

use core::mem::{offset_of, size_of};

use obs_c_oracle::media_open_seek::{
    OPEN_SEEK_LAYOUT_LEN, oracle_mp_open_seek_layout, oracle_mp_open_seek_open,
    oracle_mp_open_seek_seek,
};
use obs_media_playback::ffi::open_seek::{
    MpOpenHost, MpSeekHost, mp_open_seek_open, mp_open_seek_seek,
};
use obs_media_playback::open_options::OpenOptions;
use obs_media_playback::open_seek::{OpenFacts, SeekFacts};
use proptest::prelude::*;

use super::open_seek::{Call, Script, open_table, seek_table};

fn both_open(script: &Script) -> ((bool, Vec<Call>), (bool, Vec<Call>)) {
    let mut rust = script.clone();
    let table = open_table(&mut rust);
    // SAFETY: every pointer is set and `rust` outlives the call.
    let ok = unsafe { mp_open_seek_open(&raw const table) };
    let rust = (ok, rust.log);

    let mut c = script.clone();
    let table = open_table(&mut c);
    // SAFETY: the same table; the oracle's layout matches (see below).
    let ok = unsafe { oracle_mp_open_seek_open((&raw const table).cast()) };
    (rust, (ok, c.log))
}

fn both_seek(script: &Script, pos: i64, exact: bool) -> (Vec<Call>, Vec<Call>) {
    let mut rust = script.clone();
    let table = seek_table(&mut rust);
    // SAFETY: every pointer is set and `rust` outlives the call.
    unsafe { mp_open_seek_seek(&raw const table, pos, exact) };

    let mut c = script.clone();
    let table = seek_table(&mut c);
    // SAFETY: the same table; the oracle's layout matches (see below).
    unsafe { oracle_mp_open_seek_seek((&raw const table).cast(), pos, exact) };
    (rust.log, c.log)
}

#[test]
fn the_structs_have_the_c_layout() {
    let mut c = [0usize; OPEN_SEEK_LAYOUT_LEN];
    // SAFETY: writes OPEN_SEEK_LAYOUT_LEN values.
    unsafe { oracle_mp_open_seek_layout(&raw mut c) };
    let ours = [
        size_of::<OpenFacts>(),
        offset_of!(OpenFacts, has_format_name),
        offset_of!(OpenFacts, has_ffmpeg_options),
        offset_of!(OpenFacts, measure_duration),
        offset_of!(OpenFacts, options),
        size_of::<MpOpenHost>(),
        offset_of!(MpOpenHost, opaque),
        offset_of!(MpOpenHost, facts),
        offset_of!(MpOpenHost, find_format),
        offset_of!(MpOpenHost, log_no_format),
        offset_of!(MpOpenHost, set_buffer_size),
        offset_of!(MpOpenHost, parse_options),
        offset_of!(MpOpenHost, log_bad_options),
        offset_of!(MpOpenHost, alloc_context),
        offset_of!(MpOpenHost, set_no_buffer),
        offset_of!(MpOpenHost, set_live_probe),
        offset_of!(MpOpenHost, set_network),
        offset_of!(MpOpenHost, open_input),
        offset_of!(MpOpenHost, reconnecting),
        offset_of!(MpOpenHost, log_open_failed),
        offset_of!(MpOpenHost, find_stream_info),
        offset_of!(MpOpenHost, log_no_stream_info),
        offset_of!(MpOpenHost, close_input),
        offset_of!(MpOpenHost, publish),
        offset_of!(MpOpenHost, init_video),
        offset_of!(MpOpenHost, init_audio),
        offset_of!(MpOpenHost, log_no_streams),
        offset_of!(MpOpenHost, measure_duration),
        size_of::<SeekFacts>(),
        offset_of!(SeekFacts, has_duration),
        offset_of!(SeekFacts, is_local_file),
        offset_of!(SeekFacts, has_video),
        offset_of!(SeekFacts, has_audio),
        offset_of!(SeekFacts, seek_next_ts),
        offset_of!(SeekFacts, paused),
        offset_of!(SeekFacts, has_preload_cb),
        size_of::<MpSeekHost>(),
        offset_of!(MpSeekHost, opaque),
        offset_of!(MpSeekHost, facts),
        offset_of!(MpSeekHost, seek_frame),
        offset_of!(MpSeekHost, log_seek_failed),
        offset_of!(MpSeekHost, clear_eof),
        offset_of!(MpSeekHost, set_target),
        offset_of!(MpSeekHost, flush_video),
        offset_of!(MpSeekHost, clear_scaled),
        offset_of!(MpSeekHost, prepare),
        offset_of!(MpSeekHost, preload),
        offset_of!(MpSeekHost, flush_audio),
    ];
    assert_eq!(ours, c);
}

#[test]
fn a_quiet_reconnect_failure_matches_the_c() {
    let mut script = Script {
        open_ret: -5,
        reconnecting: true,
        ..Script::default()
    };
    script.open.options.network = true;
    let (rust, c) = both_open(&script);
    assert_eq!(rust, c);
    assert!(!c.0);
    assert!(!c.1.contains(&Call::LogOpenFailed));
}

#[test]
fn a_paused_seek_with_a_preload_matches_the_c() {
    let script = Script {
        seek: SeekFacts {
            has_duration: true,
            is_local_file: true,
            has_video: true,
            has_audio: true,
            seek_next_ts: true,
            paused: true,
            has_preload_cb: true,
        },
        ..Script::default()
    };
    let (rust, c) = both_seek(&script, 3_000_000, true);
    assert_eq!(rust, c);
    assert!(c.contains(&Call::Preload));
}

fn options() -> impl Strategy<Value = OpenOptions> {
    any::<[bool; 4]>().prop_map(|b| OpenOptions {
        buffer_size: b[0],
        no_buffer: b[1],
        live_probe: b[2],
        network: b[3],
    })
}

/// FFmpeg's result: mostly a success, so the sessions get past it.
fn ret() -> impl Strategy<Value = i32> {
    prop_oneof![3 => Just(0), 1 => 1..100_i32, 2 => -100..0_i32]
}

fn script() -> BoxedStrategy<Script> {
    (
        (any::<[bool; 3]>(), options()),
        any::<[bool; 7]>(),
        (any::<bool>(), ret(), ret(), any::<bool>()),
        (
            prop::bool::weighted(0.9),
            any::<[bool; 2]>(),
            ret(),
            any::<bool>(),
        ),
    )
        .prop_map(
            |(
                (open, options),
                seek,
                (format_found, parse_err, open_ret, reconnecting),
                (stream_info, [has_video, has_audio], seek_ret, prepared),
            )| Script {
                open: OpenFacts {
                    has_format_name: open[0],
                    has_ffmpeg_options: open[1],
                    measure_duration: open[2],
                    options,
                },
                seek: SeekFacts {
                    has_duration: seek[0],
                    is_local_file: seek[1],
                    has_video: seek[2],
                    has_audio: seek[3],
                    seek_next_ts: seek[4],
                    paused: seek[5],
                    has_preload_cb: seek[6],
                },
                format_found,
                parse_err,
                open_ret,
                reconnecting,
                stream_info,
                has_video,
                has_audio,
                seek_ret,
                prepared,
                log: Vec::new(),
            },
        )
        .boxed()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1024))]

    #[test]
    fn the_open_matches_the_c(script in script()) {
        let (rust, c) = both_open(&script);
        prop_assert_eq!(rust, c);
    }

    #[test]
    fn the_seek_matches_the_c(script in script(), pos in any::<i64>(), exact in any::<bool>()) {
        let (rust, c) = both_seek(&script, pos, exact);
        prop_assert_eq!(rust, c);
    }
}
