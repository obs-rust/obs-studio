//! Tier 3: the Rust public lifecycle and send glue of the preload cache
//! (`mp_cache_life_*()`) against the original C (`cache-life.c.h`, built as
//! `obs_c_oracle::media_cache_life`). Both touch the cache only through
//! their host table, so each case gives both the same scripted cache through
//! the same C table and compares the result and every step they called, in
//! order.

use core::ffi::c_void;
use core::mem::{offset_of, size_of};

use obs_c_oracle::media_cache_life::{
    CACHE_LIFE_LAYOUT_LEN, OracleCacheCommand, oracle_mp_cache_life_audio_layout,
    oracle_mp_cache_life_command, oracle_mp_cache_life_current_time, oracle_mp_cache_life_duration,
    oracle_mp_cache_life_frames, oracle_mp_cache_life_free, oracle_mp_cache_life_init,
    oracle_mp_cache_life_layout, oracle_mp_cache_life_preload_frame, oracle_mp_cache_life_seek_to,
    oracle_mp_cache_life_send_audio, oracle_mp_cache_life_send_video,
};
use obs_media_playback::cache_life::{AudioLayout, CacheInner, CacheMedia, CachePosition};
use obs_media_playback::cursor::{Next, Send};
use obs_media_playback::ffi::cache_life::{
    MpCacheLifeHost, mp_cache_life_audio_layout, mp_cache_life_command, mp_cache_life_current_time,
    mp_cache_life_duration, mp_cache_life_frames, mp_cache_life_free, mp_cache_life_init,
    mp_cache_life_preload_frame, mp_cache_life_seek_to, mp_cache_life_send_audio,
    mp_cache_life_send_video,
};
use obs_media_playback::media_life::{
    KILL, LifeCommand, LifePreload, PLAY, PLAY_PAUSE, PRELOAD, SEEK, STOP,
};
use proptest::prelude::*;

use super::cache_life::{Call, Script, cache_life_table};

/// Runs `rust` and `c` on two copies of `script`, each through its C
/// table: their results and call logs.
fn both<R>(
    script: &Script,
    rust: impl FnOnce(*const MpCacheLifeHost) -> R,
    c: impl FnOnce(*const c_void) -> R,
) -> ((R, Vec<Call>), (R, Vec<Call>)) {
    let mut r = script.clone();
    let t = cache_life_table(&mut r);
    let rr = rust(&raw const t);

    let mut o = script.clone();
    let t = cache_life_table(&mut o);
    let cr = c((&raw const t).cast());
    ((rr, r.log), (cr, o.log))
}

const fn oracle_command(c: LifeCommand) -> OracleCacheCommand {
    OracleCacheCommand {
        kind: c.kind,
        looping: c.looping,
        reconnecting: c.reconnecting,
        pause: c.pause,
        pos: c.pos,
    }
}

#[test]
fn the_structs_have_the_c_layout() {
    let mut c = [0usize; CACHE_LIFE_LAYOUT_LEN];
    // SAFETY: writes CACHE_LIFE_LAYOUT_LEN values.
    unsafe { oracle_mp_cache_life_layout(&raw mut c) };
    let ours = [
        size_of::<CacheInner>(),
        offset_of!(CacheInner, fill_callbacks),
        offset_of!(CacheInner, keep_preload_cb),
        offset_of!(CacheInner, keep_seek_cb),
        offset_of!(CacheInner, keep_stop_cb),
        offset_of!(CacheInner, full_decode),
        size_of::<CacheMedia>(),
        offset_of!(CacheMedia, duration),
        offset_of!(CacheMedia, has_video),
        offset_of!(CacheMedia, has_audio),
        size_of::<CachePosition>(),
        offset_of!(CachePosition, base_pts),
        offset_of!(CachePosition, speed),
        size_of::<AudioLayout>(),
        offset_of!(AudioLayout, planes),
        offset_of!(AudioLayout, offset),
        offset_of!(AudioLayout, size),
        size_of::<MpCacheLifeHost>(),
        offset_of!(MpCacheLifeHost, opaque),
        offset_of!(MpCacheLifeHost, init_mutex_value),
        offset_of!(MpCacheLifeHost, init_media),
        offset_of!(MpCacheLifeHost, open_media),
        offset_of!(MpCacheLifeHost, keep_callbacks),
        offset_of!(MpCacheLifeHost, media),
        offset_of!(MpCacheLifeHost, keep_media),
        offset_of!(MpCacheLifeHost, start_clock),
        offset_of!(MpCacheLifeHost, init_mutex),
        offset_of!(MpCacheLifeHost, init_sem),
        offset_of!(MpCacheLifeHost, init_wake),
        offset_of!(MpCacheLifeHost, log_failed),
        offset_of!(MpCacheLifeHost, copy_source),
        offset_of!(MpCacheLifeHost, create_thread),
        offset_of!(MpCacheLifeHost, set_thread_valid),
        offset_of!(MpCacheLifeHost, lock),
        offset_of!(MpCacheLifeHost, unlock),
        offset_of!(MpCacheLifeHost, wake),
        offset_of!(MpCacheLifeHost, control),
        offset_of!(MpCacheLifeHost, preload),
        offset_of!(MpCacheLifeHost, thread_valid),
        offset_of!(MpCacheLifeHost, join),
        offset_of!(MpCacheLifeHost, free_media),
        offset_of!(MpCacheLifeHost, video_count),
        offset_of!(MpCacheLifeHost, free_video_frame),
        offset_of!(MpCacheLifeHost, audio_count),
        offset_of!(MpCacheLifeHost, free_audio_segment),
        offset_of!(MpCacheLifeHost, free_arrays),
        offset_of!(MpCacheLifeHost, free_strings),
        offset_of!(MpCacheLifeHost, destroy_mutex),
        offset_of!(MpCacheLifeHost, destroy_sem),
        offset_of!(MpCacheLifeHost, has_wake),
        offset_of!(MpCacheLifeHost, destroy_wake),
        offset_of!(MpCacheLifeHost, clear),
        offset_of!(MpCacheLifeHost, position),
        offset_of!(MpCacheLifeHost, frames),
        offset_of!(MpCacheLifeHost, duration),
        offset_of!(MpCacheLifeHost, next_video),
        offset_of!(MpCacheLifeHost, next_audio),
        offset_of!(MpCacheLifeHost, has_video_cb),
        offset_of!(MpCacheLifeHost, has_audio_cb),
        offset_of!(MpCacheLifeHost, send_video),
        offset_of!(MpCacheLifeHost, send_audio),
        offset_of!(MpCacheLifeHost, video_sent),
        offset_of!(MpCacheLifeHost, audio_sent),
        offset_of!(MpCacheLifeHost, seek),
        offset_of!(MpCacheLifeHost, log_invalid_seek),
    ];
    assert_eq!(ours, c);
}

/// One entry, as the cache calls it.
#[derive(Clone, Copy, Debug)]
enum Entry {
    Init,
    Free,
    Command(LifeCommand),
    Preload,
    CurrentTime,
    Frames,
    Duration,
    SendVideo(bool),
    SendAudio,
    SeekTo(i64),
}

/// Runs `entry` through the Rust and the C on `script`: the result (the
/// getters' value, init's success as 0/1, else 0) and the call log of each.
fn run(script: &Script, entry: Entry) -> ((i64, Vec<Call>), (i64, Vec<Call>)) {
    // SAFETY (every call): the table's pointers are all set and the script
    // outlives the call; the oracle's struct mp_cache_life_host has this
    // layout (the_structs_have_the_c_layout).
    match entry {
        Entry::Init => both(
            script,
            |h| i64::from(unsafe { mp_cache_life_init(h) }),
            |h| i64::from(unsafe { oracle_mp_cache_life_init(h) }),
        ),
        Entry::Free => both(
            script,
            |h| {
                unsafe { mp_cache_life_free(h) };
                0
            },
            |h| {
                unsafe { oracle_mp_cache_life_free(h) };
                0
            },
        ),
        Entry::Command(cmd) => both(
            script,
            |h| {
                unsafe { mp_cache_life_command(h, cmd) };
                0
            },
            |h| {
                unsafe { oracle_mp_cache_life_command(h, oracle_command(cmd)) };
                0
            },
        ),
        Entry::Preload => both(
            script,
            |h| {
                unsafe { mp_cache_life_preload_frame(h) };
                0
            },
            |h| {
                unsafe { oracle_mp_cache_life_preload_frame(h) };
                0
            },
        ),
        Entry::CurrentTime => both(
            script,
            |h| unsafe { mp_cache_life_current_time(h) },
            |h| unsafe { oracle_mp_cache_life_current_time(h) },
        ),
        Entry::Frames => both(
            script,
            |h| unsafe { mp_cache_life_frames(h) },
            |h| unsafe { oracle_mp_cache_life_frames(h) },
        ),
        Entry::Duration => both(
            script,
            |h| unsafe { mp_cache_life_duration(h) },
            |h| unsafe { oracle_mp_cache_life_duration(h) },
        ),
        Entry::SendVideo(preload) => both(
            script,
            |h| {
                unsafe { mp_cache_life_send_video(h, preload) };
                0
            },
            |h| {
                unsafe { oracle_mp_cache_life_send_video(h, preload) };
                0
            },
        ),
        Entry::SendAudio => both(
            script,
            |h| {
                unsafe { mp_cache_life_send_audio(h) };
                0
            },
            |h| {
                unsafe { oracle_mp_cache_life_send_audio(h) };
                0
            },
        ),
        Entry::SeekTo(pos) => both(
            script,
            |h| {
                unsafe { mp_cache_life_seek_to(h, pos) };
                0
            },
            |h| {
                unsafe { oracle_mp_cache_life_seek_to(h, pos) };
                0
            },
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
fn a_free_with_a_thread_and_cached_frames_matches_the_c() {
    let script = Script {
        thread_valid: true,
        video_frames: 3,
        audio_segments: 2,
        ..Script::default()
    };
    let (rust, c) = run(&script, Entry::Free);
    assert_eq!(rust, c);
    assert!(c.1.contains(&Call::Join));
    assert!(c.1.contains(&Call::FreeAudioSegment(1)));
}

#[test]
fn a_due_video_frame_matches_the_c() {
    let script = Script {
        next_video: Next {
            send: Send::Frame,
            index: 4,
            timestamp: 400,
        },
        ..Script::default()
    };
    let (rust, c) = run(&script, Entry::SendVideo(false));
    assert_eq!(rust, c);
    assert!(c.1.contains(&Call::VideoSent));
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
        Just(Entry::Frames),
        Just(Entry::Duration),
        any::<bool>().prop_map(Entry::SendVideo),
        Just(Entry::SendAudio),
        any::<i64>().prop_map(Entry::SeekTo),
    ]
}

fn next() -> impl Strategy<Value = Next> {
    (
        prop_oneof![
            Just(Send::None),
            Just(Send::Frame),
            Just(Send::Seek),
            Just(Send::Preload)
        ],
        any::<usize>(),
        any::<u64>(),
    )
        .prop_map(|(send, index, timestamp)| Next {
            send,
            index,
            timestamp,
        })
}

/// A header duration: mostly ordinary, sometimes unknown
/// (`AV_NOPTS_VALUE`) or anything.
fn header_duration() -> impl Strategy<Value = i64> {
    prop_oneof![
        6 => 0..100_000_000_i64,
        1 => Just(i64::MIN),
        1 => any::<i64>(),
    ]
}

fn script() -> BoxedStrategy<Script> {
    (
        [any::<bool>(); 6],
        (header_duration(), any::<bool>(), any::<bool>()),
        [any::<bool>(); 2],
        [any::<bool>(); 3],
        (0..5_usize, 0..5_usize),
        // the C multiplies them as signed values: no overflow
        (-(1_i64 << 50)..(1_i64 << 50), 0..1000_i32),
        (any::<i64>(), any::<i64>()),
        (next(), next()),
        [any::<bool>(); 3],
    )
        .prop_map(
            |(
                ok,
                (duration, has_video, has_audio),
                [thread_valid, has_wake],
                gates,
                (video_frames, audio_segments),
                (base_pts, speed),
                (frames, cached_duration),
                (next_video, next_audio),
                [has_video_cb, has_audio_cb, seek_ok],
            )| Script {
                media_ok: ok[0],
                open_ok: ok[1],
                mutex_ok: ok[2],
                sem_ok: ok[3],
                wake_ok: ok[4],
                thread_ok: ok[5],
                media: CacheMedia {
                    duration,
                    has_video,
                    has_audio,
                },
                thread_valid,
                has_wake,
                preload: LifePreload {
                    request_preload: gates[0],
                    thread_valid: gates[1],
                    has_preload_cb: gates[2],
                },
                video_frames,
                audio_segments,
                position: CachePosition { base_pts, speed },
                frames,
                duration: cached_duration,
                next_video,
                next_audio,
                has_video_cb,
                has_audio_cb,
                seek_ok,
                log: Vec::new(),
            },
        )
        .boxed()
}

/// A segment's plane count, size and frame count: the real ones and
/// anything.
fn segment() -> impl Strategy<Value = (usize, usize, usize, u32)> {
    (
        prop_oneof![4 => 0..=8_usize, 1 => any::<usize>()],
        prop_oneof![4 => 0..100_000_usize, 1 => any::<usize>()],
        prop_oneof![4 => 0..=8_usize, 1 => any::<usize>()],
        prop_oneof![4 => 0..10_000_u32, 1 => any::<u32>()],
    )
}

proptest! {
    #[test]
    fn every_entry_matches_the_c(script in script(), entry in entry()) {
        let (rust, c) = run(&script, entry);
        prop_assert_eq!(rust, c);
    }

    #[test]
    fn the_audio_layout_matches_the_c(
        (planes, total, bytes_per_channel, frames) in segment()
    ) {
        let rust = mp_cache_life_audio_layout(planes, total, bytes_per_channel, frames);
        // SAFETY: reads nothing but its arguments; the mirror has the C
        // layout (the_structs_have_the_c_layout).
        let c = unsafe {
            oracle_mp_cache_life_audio_layout(planes, total, bytes_per_channel, frames)
        };
        prop_assert_eq!(
            rust,
            AudioLayout {
                planes: c.planes,
                offset: c.offset,
                size: c.size,
            }
        );
    }
}

/// `INNER` reaches the C as the same struct.
#[test]
fn the_inner_media_given_matches_the_c() {
    let (rust, c) = run(&Script::default(), Entry::Init);
    assert_eq!(rust, c);
    let inner = c.1.iter().find_map(|call| match call {
        Call::InitMedia(inner) => Some(*inner),
        _ => None,
    });
    assert_eq!(
        inner,
        Some(CacheInner {
            fill_callbacks: true,
            keep_preload_cb: false,
            keep_seek_cb: false,
            keep_stop_cb: false,
            full_decode: true,
        })
    );
}
