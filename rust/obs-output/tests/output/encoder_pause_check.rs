//! Tier 1: `pause_reset()`, `video_pause_check()` and `audio_pause_check()`
//! (libobs/obs-encoder-pause-check.c.h) over a model pause record and audio
//! buffer that log every lock, unlock, read and write. The cases follow
//! test/cmocka/test_encoder_pause_check.c: no pause, a frame before, inside,
//! at and past the pause end, an audio buffer cut at the start, cut at the
//! end (each plane advanced, the first NULL plane stops), dropped whole and
//! resumed, `ts_offset` taken off on every path, and the reset.
use obs_output::encoder_pause_check::{
    Buffer, MAX_AV_PLANES, Record, audio_check, reset, video_check,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Lock,
    Unlock,
    Read,
    Write,
}

/// A pause record that logs each access and checks it happens under the
/// lock.
#[derive(Default)]
struct Pause {
    last_video_ts: u64,
    ts_start: u64,
    ts_end: u64,
    ts_offset: u64,
    locked: bool,
    log: Vec<Op>,
}

impl Pause {
    fn new(ts_start: u64, ts_end: u64, ts_offset: u64) -> Self {
        Self {
            ts_start,
            ts_end,
            ts_offset,
            ..Self::default()
        }
    }

    fn access(&mut self, op: Op) {
        assert!(self.locked, "{op:?} outside the lock");
        self.log.push(op);
    }

    fn times(&self) -> [u64; 4] {
        [
            self.last_video_ts,
            self.ts_start,
            self.ts_end,
            self.ts_offset,
        ]
    }

    /// One lock first, one unlock last, nothing else around them.
    fn assert_one_lock(&self) {
        assert_eq!(self.log.first(), Some(&Op::Lock));
        assert_eq!(self.log.last(), Some(&Op::Unlock));
        let locks = self.log.iter().filter(|op| **op == Op::Lock).count();
        let unlocks = self.log.iter().filter(|op| **op == Op::Unlock).count();
        assert_eq!((locks, unlocks), (1, 1));
        assert!(!self.locked);
    }
}

impl Record for Pause {
    fn lock(&mut self) {
        assert!(!self.locked, "locked twice");
        self.locked = true;
        self.log.push(Op::Lock);
    }
    fn unlock(&mut self) {
        assert!(self.locked, "unlocked while not locked");
        self.locked = false;
        self.log.push(Op::Unlock);
    }
    fn set_last_video_ts(&mut self, ts: u64) {
        self.access(Op::Write);
        self.last_video_ts = ts;
    }
    fn ts_start(&mut self) -> u64 {
        self.access(Op::Read);
        self.ts_start
    }
    fn set_ts_start(&mut self, ts: u64) {
        self.access(Op::Write);
        self.ts_start = ts;
    }
    fn ts_end(&mut self) -> u64 {
        self.access(Op::Read);
        self.ts_end
    }
    fn set_ts_end(&mut self, ts: u64) {
        self.access(Op::Write);
        self.ts_end = ts;
    }
    fn ts_offset(&mut self) -> u64 {
        self.access(Op::Read);
        self.ts_offset
    }
    fn set_ts_offset(&mut self, ts: u64) {
        self.access(Op::Write);
        self.ts_offset = ts;
    }
}

/// An audio buffer: each plane a pointer value (`None` is NULL).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Audio {
    planes: [Option<u64>; MAX_AV_PLANES],
    frames: u32,
    timestamp: u64,
}

impl Audio {
    fn new(planes: usize, frames: u32, timestamp: u64) -> Self {
        let mut data = [None; MAX_AV_PLANES];
        for (i, plane) in data.iter_mut().enumerate().take(planes) {
            *plane = Some(0x1000 * (i as u64 + 1));
        }
        Self {
            planes: data,
            frames,
            timestamp,
        }
    }
}

impl Buffer for Audio {
    fn frames(&mut self) -> u32 {
        self.frames
    }
    fn set_frames(&mut self, frames: u32) {
        self.frames = frames;
    }
    fn timestamp(&mut self) -> u64 {
        self.timestamp
    }
    fn set_timestamp(&mut self, ts: u64) {
        self.timestamp = ts;
    }
    fn has_plane(&mut self, plane: usize) -> bool {
        self.planes[plane].is_some()
    }
    fn advance_plane(&mut self, plane: usize, bytes: u64) {
        let pointer = self.planes[plane].as_mut().expect("advanced a NULL plane");
        *pointer = pointer.wrapping_add(bytes);
    }
}

const SEC: u64 = 1_000_000_000;
const RATE: usize = 48_000;
const FLOAT: usize = 4;
/// 1024 frames at 48 kHz: 21333333 ns (truncated).
const FRAMES: u32 = 1024;
const DURATION: u64 = 21_333_333;
/// 10 ms at 48 kHz.
const CUT_NS: u64 = 10_000_000;
const CUT_FRAMES: u32 = 480;

fn audio(pause: &mut Pause, data: &mut Audio) -> bool {
    let ignore = audio_check(pause, data, RATE, FLOAT);
    pause.assert_one_lock();
    ignore
}

fn video(pause: &mut Pause, ts: u64) -> bool {
    let ignore = video_check(pause, ts);
    pause.assert_one_lock();
    ignore
}

#[test]
fn reset_clears_all_four_times_under_the_lock() {
    let mut pause = Pause::new(5, 6, 7);
    pause.last_video_ts = 4;
    reset(&mut pause);
    assert_eq!(pause.times(), [0, 0, 0, 0]);
    assert_eq!(
        pause.log,
        [
            Op::Lock,
            Op::Write,
            Op::Write,
            Op::Write,
            Op::Write,
            Op::Unlock
        ]
    );
}

#[test]
fn video_without_pause_passes_and_stores_the_timestamp() {
    let mut pause = Pause::new(0, 0, 0);
    assert!(!video(&mut pause, 42));
    assert_eq!(pause.times(), [42, 0, 0, 0]);
    // A frame stamped 0 with no pause passes too.
    assert!(!video(&mut Pause::new(0, 0, 0), 0));
}

#[test]
fn video_before_the_pause_start_passes() {
    let mut pause = Pause::new(SEC, 0, 0);
    assert!(!video(&mut pause, SEC - 1));
    assert_eq!(pause.times(), [SEC - 1, SEC, 0, 0]);
}

#[test]
fn video_at_and_inside_the_pause_is_dropped() {
    for ts in [SEC, SEC + 1, 3 * SEC] {
        let mut pause = Pause::new(SEC, 0, 9);
        assert!(video(&mut pause, ts));
        assert_eq!(pause.times(), [ts, SEC, 0, 9]);
    }
    // Before the end is reached, a set end still drops the frame.
    let mut pause = Pause::new(SEC, 2 * SEC, 0);
    assert!(video(&mut pause, 2 * SEC - 1));
    assert_eq!(pause.times(), [2 * SEC - 1, SEC, 2 * SEC, 0]);
}

#[test]
fn video_at_the_pause_end_ends_the_pause_and_passes() {
    let mut pause = Pause::new(SEC, 2 * SEC, 5);
    assert!(!video(&mut pause, 2 * SEC));
    assert_eq!(pause.times(), [2 * SEC, 0, 0, 5]);
}

#[test]
fn video_past_the_pause_end_ends_the_pause_and_passes() {
    let mut pause = Pause::new(SEC, 2 * SEC, 0);
    assert!(!video(&mut pause, 2 * SEC + 1));
    assert_eq!(pause.times(), [2 * SEC + 1, 0, 0, 0]);
}

#[test]
fn audio_without_pause_passes_untouched_but_for_the_offset() {
    let mut pause = Pause::new(0, 0, 100);
    let mut data = Audio::new(2, FRAMES, SEC);
    let before = data.clone();
    assert!(!audio(&mut pause, &mut data));
    assert_eq!(data.planes, before.planes);
    assert_eq!(data.frames, FRAMES);
    assert_eq!(data.timestamp, SEC - 100);
    assert_eq!(pause.times(), [0, 0, 0, 100]);
}

#[test]
fn audio_before_the_pause_start_passes() {
    let mut pause = Pause::new(SEC + DURATION + 1, 0, 0);
    let mut data = Audio::new(1, FRAMES, SEC);
    assert!(!audio(&mut pause, &mut data));
    assert_eq!(data, Audio::new(1, FRAMES, SEC));
    assert_eq!(pause.times(), [0, SEC + DURATION + 1, 0, 0]);
}

#[test]
fn audio_cut_at_the_pause_start() {
    let mut pause = Pause::new(SEC + CUT_NS, 0, 7);
    let mut data = Audio::new(2, FRAMES, SEC);
    assert!(!audio(&mut pause, &mut data));
    // The frames before the start stay; nothing else moves.
    assert_eq!(data.frames, CUT_FRAMES);
    assert_eq!(data.planes, Audio::new(2, FRAMES, SEC).planes);
    assert_eq!(data.timestamp, SEC - 7);
    assert_eq!(pause.times(), [0, SEC + CUT_NS, 0, 7]);
}

#[test]
fn audio_with_the_start_on_its_first_frame_is_dropped() {
    let mut pause = Pause::new(SEC, 0, 0);
    let mut data = Audio::new(1, FRAMES, SEC);
    assert!(audio(&mut pause, &mut data));
    assert_eq!(data.frames, 0);
    assert_eq!(data.timestamp, SEC);
    assert_eq!(pause.times(), [0, SEC, 0, 0]);
}

#[test]
fn audio_with_the_start_on_its_end_keeps_the_truncated_frames() {
    let mut pause = Pause::new(SEC + DURATION, 0, 0);
    let mut data = Audio::new(1, FRAMES, SEC);
    assert!(!audio(&mut pause, &mut data));
    // 21333333 ns back to frames truncates to 1023.
    assert_eq!(data.frames, FRAMES - 1);
}

#[test]
fn audio_inside_the_pause_is_dropped_whole() {
    let mut pause = Pause::new(SEC / 2, 0, 3);
    let mut data = Audio::new(2, FRAMES, SEC);
    assert!(audio(&mut pause, &mut data));
    assert_eq!(data.frames, FRAMES);
    assert_eq!(data.planes, Audio::new(2, FRAMES, SEC).planes);
    assert_eq!(data.timestamp, SEC - 3);
    assert_eq!(pause.times(), [0, SEC / 2, 0, 3]);
    // A set end after the buffer drops it too.
    let mut pause = Pause::new(SEC / 2, 2 * SEC, 0);
    let mut data = Audio::new(1, FRAMES, SEC);
    assert!(audio(&mut pause, &mut data));
    assert_eq!(pause.times(), [0, SEC / 2, 2 * SEC, 0]);
}

#[test]
fn audio_cut_at_the_pause_end_advances_each_plane() {
    let mut pause = Pause::new(SEC / 2, SEC + CUT_NS, 11);
    let mut data = Audio::new(3, FRAMES, SEC);
    assert!(!audio(&mut pause, &mut data));
    let bytes = u64::from(CUT_FRAMES) * FLOAT as u64;
    let mut planes = Audio::new(3, FRAMES, SEC).planes;
    for plane in planes.iter_mut().flatten() {
        *plane += bytes;
    }
    assert_eq!(data.planes, planes);
    assert_eq!(data.frames, FRAMES - CUT_FRAMES);
    // Stamped with the pause start, then the offset is taken off.
    assert_eq!(data.timestamp, SEC / 2 - 11);
    assert_eq!(pause.times(), [0, 0, 0, 11]);
}

#[test]
fn audio_cut_at_the_pause_end_stops_at_the_first_null_plane() {
    let mut pause = Pause::new(SEC / 2, SEC + CUT_NS, 0);
    let mut data = Audio::new(MAX_AV_PLANES, FRAMES, SEC);
    data.planes[2] = None;
    let mut expected = data.planes;
    assert!(!audio(&mut pause, &mut data));
    let bytes = u64::from(CUT_FRAMES) * FLOAT as u64;
    expected[0] = expected[0].map(|p| p + bytes);
    expected[1] = expected[1].map(|p| p + bytes);
    assert_eq!(data.planes, expected);

    // Every plane set: all eight move.
    let mut pause = Pause::new(SEC / 2, SEC + CUT_NS, 0);
    let mut data = Audio::new(MAX_AV_PLANES, FRAMES, SEC);
    assert!(!audio(&mut pause, &mut data));
    for (i, plane) in data.planes.iter().enumerate() {
        assert_eq!(*plane, Some(0x1000 * (i as u64 + 1) + bytes));
    }

    // A first NULL plane: nothing moves, the rest is still cut.
    let mut pause = Pause::new(SEC / 2, SEC + CUT_NS, 0);
    let mut data = Audio::new(0, FRAMES, SEC);
    assert!(!audio(&mut pause, &mut data));
    assert_eq!(data.planes, [None; MAX_AV_PLANES]);
    assert_eq!(data.frames, FRAMES - CUT_FRAMES);
}

#[test]
fn audio_with_the_end_on_either_end_of_it_ends_the_pause() {
    // The end at the buffer's end: the cut truncates, so one frame is left.
    let mut pause = Pause::new(SEC / 2, SEC + DURATION, 0);
    let mut data = Audio::new(1, FRAMES, SEC);
    assert!(!audio(&mut pause, &mut data));
    // 21333333 ns is 1023 frames, so one is left.
    assert_eq!(data.frames, 1);
    assert_eq!(pause.times(), [0, 0, 0, 0]);

    let mut pause = Pause::new(SEC / 2, SEC + DURATION, 0);
    let mut data = Audio::new(1, 48_000, SEC);
    // A whole second: the end at 1.021 s keeps the frames after it.
    assert!(!audio(&mut pause, &mut data));
    assert_eq!(data.frames, 48_000 - 1023);

    // An end on the buffer's first frame keeps it whole.
    let mut pause = Pause::new(SEC / 2, SEC, 0);
    let mut data = Audio::new(1, FRAMES, SEC);
    assert!(!audio(&mut pause, &mut data));
    assert_eq!(data.frames, FRAMES);
    assert_eq!(data.timestamp, SEC / 2);
    assert_eq!(pause.times(), [0, 0, 0, 0]);
}

#[test]
fn audio_cut_to_nothing_is_dropped() {
    // At 50 kHz a frame is exactly 20000 ns: the end on a one-frame
    // buffer's end cuts its one frame, and the buffer is dropped.
    let mut pause = Pause::new(SEC / 2, SEC + 20_000, 0);
    let mut data = Audio::new(1, 1, SEC);
    assert!(audio_check(&mut pause, &mut data, 50_000, FLOAT));
    pause.assert_one_lock();
    assert_eq!(data.frames, 0);
    assert_eq!(pause.times(), [0, 0, 0, 0]);
}

#[test]
fn audio_after_an_ended_pause_resumes() {
    let mut pause = Pause::new(SEC / 2, SEC - 1, 13);
    let mut data = Audio::new(2, FRAMES, SEC);
    assert!(!audio(&mut pause, &mut data));
    assert_eq!(data.planes, Audio::new(2, FRAMES, SEC).planes);
    assert_eq!(data.frames, FRAMES);
    assert_eq!(data.timestamp, SEC - 13);
    assert_eq!(pause.times(), [0, 0, 0, 13]);
    // An empty buffer after the end is dropped, and still resumes.
    let mut pause = Pause::new(SEC / 2, SEC - 1, 0);
    let mut data = Audio::new(1, 0, SEC);
    assert!(audio(&mut pause, &mut data));
    assert_eq!(pause.times(), [0, 0, 0, 0]);
}

#[test]
fn audio_offset_wraps_and_is_taken_off_every_path() {
    // Off, after, inside, cut at start, cut at end, resumed.
    let cases = [
        (0, 0),
        (2 * SEC, 0),
        (SEC / 2, 0),
        (SEC + CUT_NS, 0),
        (SEC / 2, SEC + CUT_NS),
        (SEC / 2, SEC - 1),
    ];
    for (ts_start, ts_end) in cases {
        let mut pause = Pause::new(ts_start, ts_end, SEC + 5);
        let mut data = Audio::new(1, FRAMES, SEC);
        audio(&mut pause, &mut data);
        let stamped = if ts_end == SEC + CUT_NS { SEC / 2 } else { SEC };
        assert_eq!(data.timestamp, stamped.wrapping_sub(SEC + 5));
        assert_eq!(pause.ts_offset, SEC + 5);
    }
}

#[test]
fn audio_conversions_truncate() {
    // 44.1 kHz: 1024 frames are 23219954 ns (truncated); a 1 ms cut is 44
    // frames (44.1 truncated).
    let mut pause = Pause::new(SEC + 1_000_000, 0, 0);
    let mut data = Audio::new(1, FRAMES, SEC);
    assert!(!audio_check(&mut pause, &mut data, 44_100, FLOAT));
    assert_eq!(data.frames, 44);
    // The start one ns past the 44.1 kHz buffer's end passes it whole.
    let mut pause = Pause::new(SEC + 23_219_955, 0, 0);
    let mut data = Audio::new(1, FRAMES, SEC);
    assert!(!audio_check(&mut pause, &mut data, 44_100, FLOAT));
    assert_eq!(data.frames, FRAMES);
    let mut pause = Pause::new(SEC + 23_219_954, 0, 0);
    let mut data = Audio::new(1, FRAMES, SEC);
    assert!(!audio_check(&mut pause, &mut data, 44_100, FLOAT));
    assert_eq!(data.frames, FRAMES - 1);
}

#[test]
fn audio_sample_rate_zero_without_pause_passes() {
    let mut pause = Pause::new(0, 0, 0);
    let mut data = Audio::new(1, FRAMES, SEC);
    assert!(!audio_check(&mut pause, &mut data, 0, FLOAT));
}

#[test]
#[should_panic]
fn audio_sample_rate_zero_with_pause_traps() {
    let mut pause = Pause::new(SEC, 0, 0);
    let mut data = Audio::new(1, FRAMES, SEC);
    audio_check(&mut pause, &mut data, 0, FLOAT);
}
