//! Tier 3: the Rust public lifecycle (`mp_life_*()`) against the original C
//! (`media-life.c.h`, built as `obs_c_oracle::media_media_life`). Both touch
//! the media only through their host table, so each case gives both the
//! same scripted media through the same C table and compares the result and
//! every step they called, in order.

use core::ffi::c_void;
use core::mem::{offset_of, size_of};

use obs_c_oracle::media_media_life::{
    MEDIA_LIFE_LAYOUT_LEN, OracleLifeCommand, OracleLifeOptions, oracle_mp_life_command,
    oracle_mp_life_current_time, oracle_mp_life_duration, oracle_mp_life_frames,
    oracle_mp_life_free, oracle_mp_life_init, oracle_mp_life_normalize,
    oracle_mp_life_preload_frame, oracle_mp_media_life_layout,
};
use obs_media_playback::ffi::media_life::{
    MpLifeHost, mp_life_command, mp_life_current_time, mp_life_duration, mp_life_frames,
    mp_life_free, mp_life_init, mp_life_normalize, mp_life_preload_frame,
};
use obs_media_playback::media_life::{
    KILL, LifeCommand, LifeFacts, LifeOptions, LifePosition, LifePreload, LifeSettings, PLAY,
    PLAY_PAUSE, PRELOAD, SEEK, STOP,
};
use proptest::prelude::*;

use super::media_life::{Call, Script, life_table};

/// Runs `rust` and `c` on two copies of `script`, each through its C
/// table: their results and call logs.
fn both<R>(
    script: &Script,
    rust: impl FnOnce(*const MpLifeHost) -> R,
    c: impl FnOnce(*const c_void) -> R,
) -> ((R, Vec<Call>), (R, Vec<Call>)) {
    let mut r = script.clone();
    let t = life_table(&mut r);
    let rr = rust(&raw const t);

    let mut o = script.clone();
    let t = life_table(&mut o);
    let cr = c((&raw const t).cast());
    ((rr, r.log), (cr, o.log))
}

const fn oracle_command(c: LifeCommand) -> OracleLifeCommand {
    OracleLifeCommand {
        kind: c.kind,
        looping: c.looping,
        reconnecting: c.reconnecting,
        pause: c.pause,
        pos: c.pos,
    }
}

#[test]
fn the_structs_have_the_c_layout() {
    let mut c = [0usize; MEDIA_LIFE_LAYOUT_LEN];
    // SAFETY: writes MEDIA_LIFE_LAYOUT_LEN values.
    unsafe { oracle_mp_media_life_layout(&raw mut c) };
    let ours = [
        size_of::<LifeOptions>(),
        offset_of!(LifeOptions, is_local_file),
        offset_of!(LifeOptions, full_decode),
        offset_of!(LifeOptions, measure_duration),
        offset_of!(LifeOptions, speed),
        size_of::<LifeSettings>(),
        offset_of!(LifeSettings, speed),
        offset_of!(LifeSettings, measure_duration),
        size_of::<LifeCommand>(),
        offset_of!(LifeCommand, kind),
        offset_of!(LifeCommand, looping),
        offset_of!(LifeCommand, reconnecting),
        offset_of!(LifeCommand, pause),
        offset_of!(LifeCommand, pos),
        size_of::<LifePreload>(),
        offset_of!(LifePreload, request_preload),
        offset_of!(LifePreload, thread_valid),
        offset_of!(LifePreload, has_preload_cb),
        size_of::<LifePosition>(),
        offset_of!(LifePosition, base_pts),
        offset_of!(LifePosition, speed),
        offset_of!(LifePosition, start_time),
        size_of::<LifeFacts>(),
        offset_of!(LifeFacts, has_fmt),
        offset_of!(LifeFacts, video_index),
        offset_of!(LifeFacts, nb_frames),
        offset_of!(LifeFacts, rate_num),
        offset_of!(LifeFacts, rate_den),
        offset_of!(LifeFacts, header_duration),
        offset_of!(LifeFacts, measured_duration),
        offset_of!(LifeFacts, measured_frames),
        size_of::<MpLifeHost>(),
        offset_of!(MpLifeHost, opaque),
        offset_of!(MpLifeHost, options),
        offset_of!(MpLifeHost, prepare),
        offset_of!(MpLifeHost, register_ffmpeg),
        offset_of!(MpLifeHost, start_clock),
        offset_of!(MpLifeHost, init_mutex),
        offset_of!(MpLifeHost, init_sem),
        offset_of!(MpLifeHost, init_wake),
        offset_of!(MpLifeHost, log_failed),
        offset_of!(MpLifeHost, copy_source),
        offset_of!(MpLifeHost, create_thread),
        offset_of!(MpLifeHost, set_thread_valid),
        offset_of!(MpLifeHost, lock),
        offset_of!(MpLifeHost, unlock),
        offset_of!(MpLifeHost, wake),
        offset_of!(MpLifeHost, control),
        offset_of!(MpLifeHost, preload),
        offset_of!(MpLifeHost, thread_valid),
        offset_of!(MpLifeHost, join),
        offset_of!(MpLifeHost, free_decoders),
        offset_of!(MpLifeHost, free_packets),
        offset_of!(MpLifeHost, close_input),
        offset_of!(MpLifeHost, destroy_mutex),
        offset_of!(MpLifeHost, destroy_sem),
        offset_of!(MpLifeHost, has_wake),
        offset_of!(MpLifeHost, destroy_wake),
        offset_of!(MpLifeHost, free_scaler),
        offset_of!(MpLifeHost, free_strings),
        offset_of!(MpLifeHost, clear),
        offset_of!(MpLifeHost, position),
        offset_of!(MpLifeHost, facts),
        offset_of!(MpLifeHost, log_no_video),
        offset_of!(MpLifeHost, log_estimate),
    ];
    assert_eq!(ours, c);
}

/// One public entry, as the media calls it.
#[derive(Clone, Copy, Debug)]
enum Entry {
    Init,
    Free,
    Command(LifeCommand),
    Preload,
    CurrentTime,
    Duration,
    Frames,
}

/// Runs `entry` through the Rust and the C on `script`: the result (the
/// getters' value, init's success as 0/1, else 0) and the call log of each.
fn run(script: &Script, entry: Entry) -> ((i64, Vec<Call>), (i64, Vec<Call>)) {
    // SAFETY (every call): the table's pointers are all set and the script
    // outlives the call; the oracle's struct mp_life_host has this layout
    // (the_structs_have_the_c_layout).
    match entry {
        Entry::Init => both(
            script,
            |h| i64::from(unsafe { mp_life_init(h) }),
            |h| i64::from(unsafe { oracle_mp_life_init(h) }),
        ),
        Entry::Free => both(
            script,
            |h| {
                unsafe { mp_life_free(h) };
                0
            },
            |h| {
                unsafe { oracle_mp_life_free(h) };
                0
            },
        ),
        Entry::Command(cmd) => both(
            script,
            |h| {
                unsafe { mp_life_command(h, cmd) };
                0
            },
            |h| {
                unsafe { oracle_mp_life_command(h, oracle_command(cmd)) };
                0
            },
        ),
        Entry::Preload => both(
            script,
            |h| {
                unsafe { mp_life_preload_frame(h) };
                0
            },
            |h| {
                unsafe { oracle_mp_life_preload_frame(h) };
                0
            },
        ),
        Entry::CurrentTime => both(
            script,
            |h| unsafe { mp_life_current_time(h) },
            |h| unsafe { oracle_mp_life_current_time(h) },
        ),
        Entry::Duration => both(
            script,
            |h| unsafe { mp_life_duration(h) },
            |h| unsafe { oracle_mp_life_duration(h) },
        ),
        Entry::Frames => both(
            script,
            |h| unsafe { mp_life_frames(h) },
            |h| unsafe { oracle_mp_life_frames(h) },
        ),
    }
}

#[test]
fn an_init_whose_thread_cannot_start_matches_the_c() {
    let script = Script {
        thread_ok: false,
        ..Script::default()
    };
    let (rust, c) = run(&script, Entry::Init);
    assert_eq!(rust, c);
    assert_eq!(c.0, 0);
    assert!(c.1.contains(&Call::FreeStrings));
}

#[test]
fn a_free_with_a_thread_matches_the_c() {
    let script = Script {
        thread_valid: true,
        ..Script::default()
    };
    let (rust, c) = run(&script, Entry::Free);
    assert_eq!(rust, c);
    assert!(c.1.contains(&Call::Join));
}

fn options() -> impl Strategy<Value = LifeOptions> {
    (
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        prop_oneof![4 => -5..210_i32, 1 => any::<i32>()],
    )
        .prop_map(
            |(is_local_file, full_decode, measure_duration, speed)| LifeOptions {
                is_local_file,
                full_decode,
                measure_duration,
                speed,
            },
        )
}

fn command() -> impl Strategy<Value = LifeCommand> {
    (
        prop_oneof![
            Just(PLAY),
            Just(PLAY_PAUSE),
            Just(PRELOAD),
            Just(STOP),
            Just(SEEK),
            Just(KILL)
        ],
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<i64>(),
    )
        .prop_map(|(kind, looping, reconnecting, pause, pos)| LifeCommand {
            kind,
            looping,
            reconnecting,
            pause,
            pos,
        })
}

fn entry() -> impl Strategy<Value = Entry> {
    prop_oneof![
        Just(Entry::Init),
        Just(Entry::Free),
        command().prop_map(Entry::Command),
        Just(Entry::Preload),
        Just(Entry::CurrentTime),
        Just(Entry::Duration),
        Just(Entry::Frames),
    ]
}

/// A duration or timestamp: mostly ordinary, sometimes unknown
/// (`AV_NOPTS_VALUE`). The C multiplies and divides them as signed values,
/// so no extreme ones otherwise.
fn time() -> impl Strategy<Value = i64> {
    prop_oneof![
        6 => -1000..100_000_000_i64,
        1 => Just(i64::MIN),
        1 => -(1_i64 << 40)..(1_i64 << 40),
    ]
}

fn facts() -> impl Strategy<Value = LifeFacts> {
    (
        any::<bool>(),
        -2..3_i32,
        prop_oneof![Just(0_i64), -5..1000_i64],
        // a rate the C converts without undefined behaviour: no 0
        // denominator (see clock::frames)
        0..240_i32,
        1..120_i32,
        time(),
        prop_oneof![Just(0_i64), 0..100_000_000_i64],
        prop_oneof![Just(0_i64), 0..1000_i64],
    )
        .prop_map(
            |(
                has_fmt,
                video_index,
                nb_frames,
                rate_num,
                rate_den,
                header_duration,
                measured_duration,
                measured_frames,
            )| LifeFacts {
                has_fmt,
                video_index,
                nb_frames,
                rate_num,
                rate_den,
                header_duration,
                measured_duration,
                measured_frames,
            },
        )
}

fn script() -> BoxedStrategy<Script> {
    (
        options(),
        [any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>()],
        any::<bool>(),
        any::<bool>(),
        [any::<bool>(), any::<bool>(), any::<bool>()],
        (
            -(1_i64 << 50)..(1_i64 << 50),
            0..1000_i32,
            -(1_i64 << 50)..(1_i64 << 50),
        ),
        facts(),
    )
        .prop_map(
            |(options, ok, thread_valid, has_wake, gates, (base_pts, speed, start_time), facts)| {
                Script {
                    options,
                    mutex_ok: ok[0],
                    sem_ok: ok[1],
                    wake_ok: ok[2],
                    thread_ok: ok[3],
                    thread_valid,
                    has_wake,
                    preload: LifePreload {
                        request_preload: gates[0],
                        thread_valid: gates[1],
                        has_preload_cb: gates[2],
                    },
                    position: LifePosition {
                        base_pts,
                        speed,
                        start_time,
                    },
                    facts,
                    log: Vec::new(),
                }
            },
        )
        .boxed()
}

proptest! {
    #[test]
    fn the_normalised_options_match_the_c(options in options()) {
        let c = oracle_mp_life_normalize_of(options);
        prop_assert_eq!(mp_life_normalize(options), c);
    }

    #[test]
    fn every_entry_matches_the_c(script in script(), entry in entry()) {
        let (rust, c) = run(&script, entry);
        prop_assert_eq!(rust, c);
    }
}

/// `oracle_mp_life_normalize()` of `options`, as the Rust struct.
fn oracle_mp_life_normalize_of(o: LifeOptions) -> LifeSettings {
    // SAFETY: reads nothing but its argument, whose mirror has the C layout.
    let s = unsafe {
        oracle_mp_life_normalize(OracleLifeOptions {
            is_local_file: o.is_local_file,
            full_decode: o.full_decode,
            measure_duration: o.measure_duration,
            speed: o.speed,
        })
    };
    LifeSettings {
        speed: s.speed,
        measure_duration: s.measure_duration,
    }
}
