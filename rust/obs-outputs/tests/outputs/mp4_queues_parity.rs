//! Tier 3: the Rust packet queues against the original ones of `mp4-mux.c.h`
//! (`obs-c-oracle/legacy/obs-outputs-mp4-queues.inc`), through the same C ABI.
//! After every step of a recording, both say the same about every track, and
//! both hand out and release the same packets in the same order.
//!
//! The generated recordings leave out a timebase of 0, which the C divides by
//! (the Rust gives time 0), and times that overflow the C's signed numbers.
//! They need no limit for `util_mul_div64`, whose `_udiv128` stops the process on
//! MSVC x64 if a result needs more than 64 bits: the queues scale only the length
//! of the longest track, and up to 80 packets of at most 2^32 - 1 ticks each give
//! less than 2^49 milliseconds.

use super::mp4_queues::{AUDIO, Api, CHAPTERS, PACKET, Queues, RUST, Tables, VIDEO};
use core::ffi::c_void;
use obs_c_oracle::parity::cases;
use obs_outputs::ffi::mp4::Mp4Track;
use obs_outputs::ffi::mp4_queues::*;
use proptest::prelude::*;

#[allow(improper_ctypes)] // Mp4Queues is opaque to the C
unsafe extern "C" {
    fn oracle_outputs_mp4_queues_create(
        negative_cts: bool,
        release: Mp4Release,
        param: *mut c_void,
    ) -> *mut Mp4Queues;
    fn oracle_outputs_mp4_queues_destroy(queues: *mut Mp4Queues);
    fn oracle_outputs_mp4_queues_add_track(
        queues: *mut Mp4Queues,
        info: *const Mp4TrackInfo,
    ) -> usize;
    fn oracle_outputs_mp4_queues_push(
        queues: *mut Mp4Queues,
        track: usize,
        packet: *const Mp4Packet,
    ) -> bool;
    fn oracle_outputs_mp4_queues_queued(queues: *const Mp4Queues, track: usize) -> usize;
    fn oracle_outputs_mp4_queues_ready(queues: *const Mp4Queues, next_frag_pts: i64) -> bool;
    fn oracle_outputs_mp4_queues_duration(queues: *const Mp4Queues) -> u64;
    fn oracle_outputs_mp4_queues_collect(
        queues: *mut Mp4Queues,
        track: usize,
        next_frag_pts: i64,
    ) -> u64;
    fn oracle_outputs_mp4_queues_describe(
        queues: *const Mp4Queues,
        track: usize,
        out: *mut Mp4Track,
    );
    fn oracle_outputs_mp4_queues_begin_chunk(
        queues: *mut Mp4Queues,
        track: usize,
        pos: i64,
    ) -> bool;
    fn oracle_outputs_mp4_queues_take(
        queues: *mut Mp4Queues,
        track: usize,
        packet: *mut Mp4Packet,
    ) -> bool;
    fn oracle_outputs_mp4_queues_end_chunk(queues: *mut Mp4Queues, track: usize, pos: i64);
    fn oracle_outputs_mp4_placeholder(mov: bool, out: *mut u8) -> usize;
    fn oracle_outputs_mp4_mdat_header(size: u64, large_size: u64, out: *mut u8) -> usize;
}

const C: Api = Api {
    create: oracle_outputs_mp4_queues_create,
    destroy: oracle_outputs_mp4_queues_destroy,
    add_track: oracle_outputs_mp4_queues_add_track,
    push: oracle_outputs_mp4_queues_push,
    queued: oracle_outputs_mp4_queues_queued,
    ready: oracle_outputs_mp4_queues_ready,
    duration: oracle_outputs_mp4_queues_duration,
    collect: oracle_outputs_mp4_queues_collect,
    describe: oracle_outputs_mp4_queues_describe,
    begin_chunk: oracle_outputs_mp4_queues_begin_chunk,
    take: oracle_outputs_mp4_queues_take,
    end_chunk: oracle_outputs_mp4_queues_end_chunk,
};

#[derive(Clone, Copy, Debug)]
enum Step {
    /// `gap` after the packet before, in the timebase of the track
    Push {
        track: usize,
        gap: i64,
        offset: i64,
        size: usize,
        keyframe: bool,
    },
    /// All tracks, up to this time
    Fragment { next_frag_pts: i64 },
    /// One track, and only some of its packets. Comes last: the muxer goes away.
    Partial { track: usize, limit: usize },
}

#[derive(Clone, Debug)]
struct Recording {
    negative_cts: bool,
    /// Timebase and sample size of the audio tracks
    audio: Vec<(u32, u32)>,
    chapters: bool,
    start: i64,
    steps: Vec<Step>,
    finish: Option<Step>,
}

#[derive(Debug, PartialEq)]
enum Event {
    Pushed(bool),
    Collected(u64),
    Wrote(Option<Vec<usize>>),
    State(Vec<Tables>, Vec<usize>, u64, bool),
}

/// Everything the queues say during a recording, and the packets they took out
/// and released.
fn play(api: Api, recording: &Recording) -> (Vec<Event>, Vec<usize>, Vec<usize>) {
    let mut queues = Queues::new(api, recording.negative_cts);
    let mut events = Vec::new();
    let mut tracks = vec![(queues.add(VIDEO, 60, 0), 60)];
    for &(timebase_den, sample_size) in &recording.audio {
        tracks.push((queues.add(AUDIO, timebase_den, sample_size), timebase_den));
    }
    if recording.chapters {
        tracks.push((queues.add(CHAPTERS, 1000, 0), 1000));
    }
    let mut dts = vec![recording.start; tracks.len()];
    let mut pos = 100;
    let mut last_time = 1;

    let write = |queues: &mut Queues, events: &mut Vec<Event>, track, pos: &mut i64, limit| {
        let sizes = queues.write(track, *pos, limit);
        *pos += sizes.iter().flatten().sum::<usize>() as i64;
        events.push(Event::Wrote(sizes));
    };
    for &step in recording.steps.iter().chain(&recording.finish) {
        match step {
            Step::Push {
                track,
                gap,
                offset,
                size,
                keyframe,
            } => {
                // One past the end is no track.
                let index = track % (tracks.len() + 1);
                let (handle, timebase_den) = *tracks.get(index).unwrap_or(&(tracks.len() + 9, 60));
                let time = dts.get_mut(index).map_or(0, |dts| {
                    *dts += gap;
                    *dts
                });
                last_time = (time + offset) * 1_000_000 / i64::from(timebase_den);
                events.push(Event::Pushed(queues.push(
                    handle,
                    Mp4Packet {
                        size,
                        pts: time + offset,
                        dts: time,
                        timebase_den: timebase_den as i32,
                        keyframe,
                        ..PACKET
                    },
                )));
            }
            Step::Fragment { next_frag_pts } => {
                for &(track, _) in &tracks {
                    events.push(Event::Collected(queues.collect(track, next_frag_pts)));
                }
                events.push(state(&queues, &tracks, last_time));
                for &(track, _) in &tracks {
                    write(&mut queues, &mut events, track, &mut pos, usize::MAX);
                }
            }
            Step::Partial { track, limit } => {
                let (track, _) = tracks[track % tracks.len()];
                events.push(Event::Collected(queues.collect(track, last_time)));
                write(&mut queues, &mut events, track, &mut pos, limit);
            }
        }
        events.push(state(&queues, &tracks, last_time));
    }
    let taken = queues.taken.clone();
    (events, taken, queues.end())
}

fn state(queues: &Queues, tracks: &[(usize, u32)], time: i64) -> Event {
    Event::State(
        tracks
            .iter()
            .map(|&(track, _)| queues.tables(track))
            .collect(),
        tracks
            .iter()
            .map(|&(track, _)| queues.queued(track))
            .collect(),
        queues.duration(),
        queues.ready(time),
    )
}

fn step() -> impl Strategy<Value = Step> {
    let gap = prop_oneof![
        8 => Just(1i64),
        4 => Just(1024i64),
        2 => 0i64..5000,
        1 => -2000i64..0,
        1 => any::<i32>().prop_map(i64::from),
    ];
    let offset = prop_oneof![6 => 0i64..4, 2 => -5i64..1000, 1 => -(1i64 << 29)..1 << 29];
    let size =
        prop_oneof![1 => Just(0usize), 6 => 1usize..5000, 1 => (1usize << 32) - 2..(1 << 32) + 2];
    prop_oneof![
        12 => (any::<usize>(), gap, offset, size, prop::bool::weighted(0.2)).prop_map(
            |(track, gap, offset, size, keyframe)| Step::Push {
                track,
                gap,
                offset,
                size,
                keyframe,
            }
        ),
        2 => prop_oneof![Just(0i64), 1i64..3_000_000, any::<i32>().prop_map(i64::from)]
            .prop_map(|next_frag_pts| Step::Fragment { next_frag_pts }),
    ]
}

fn recording() -> impl Strategy<Value = Recording> {
    let audio = (
        prop_oneof![Just(48000u32), Just(44100u32), 1u32..200_000],
        prop_oneof![2 => Just(0u32), 1 => 1u32..64],
    );
    (
        any::<bool>(),
        prop::collection::vec(audio, 0..4),
        any::<bool>(),
        prop_oneof![Just(0i64), -100i64..100, any::<i32>().prop_map(i64::from)],
        prop::collection::vec(step(), 0..80),
        prop_oneof![
            Just(None),
            Just(Some(Step::Fragment { next_frag_pts: 0 })),
            (any::<usize>(), 0usize..6)
                .prop_map(|(track, limit)| Some(Step::Partial { track, limit })),
        ],
    )
        .prop_map(
            |(negative_cts, audio, chapters, start, steps, finish)| Recording {
                negative_cts,
                audio,
                chapters,
                start,
                steps,
                finish,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(cases(4096)))]

    #[test]
    fn generated_recordings_match_oracle(recording in recording()) {
        let rust = play(RUST, &recording);
        let c = play(C, &recording);
        prop_assert_eq!(rust, c);
    }
}

#[test]
fn headers_match_oracle() {
    let sizes = [
        0,
        8,
        u64::from(u32::MAX) - 1,
        u64::from(u32::MAX),
        1 << 32,
        u64::MAX,
    ];
    for size in sizes {
        for large_size in sizes {
            let (mut rust, mut c) = ([0u8; 16], [0u8; 16]);
            unsafe {
                assert_eq!(
                    obs_outputs_mp4_mdat_header(size, large_size, rust.as_mut_ptr()),
                    oracle_outputs_mp4_mdat_header(size, large_size, c.as_mut_ptr())
                );
            }
            assert_eq!(rust, c);
        }
    }
    for mov in [false, true] {
        let (mut rust, mut c) = ([0u8; 16], [0u8; 16]);
        unsafe {
            assert_eq!(
                obs_outputs_mp4_placeholder(mov, rust.as_mut_ptr()),
                oracle_outputs_mp4_placeholder(mov, c.as_mut_ptr())
            );
        }
        assert_eq!(rust, c);
    }
}
