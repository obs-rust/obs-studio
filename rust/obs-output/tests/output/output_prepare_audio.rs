//! Tier 1 (#6729): `prepare_audio()` on a recording model of the output's
//! fields. Each case checks the result, the packet written to `new` (or
//! that `new` is untouched), `video_start_ts` afterwards, and every field
//! access in order: no pause read on passthrough or once the video start is
//! set, the pause read and the write of the video start only under the
//! lock, `sample_rate` once for each conversion, `planes` once for each
//! plane plus once to end the loop and `audio_size` once for each plane.
//! A proptest compares any output and packet with a model of the C written
//! on exact (u128) arithmetic.
use core::ptr;
use obs_output::output_prepare_audio::{
    AudioData, MAX_AV_PLANES, PrepareAudioFields, prepare_audio,
};
use proptest::prelude::*;

/// `OBS_OUTPUT_VIDEO`.
const VIDEO: u32 = 1;
const NS: u128 = 1_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Flags,
    VideoStartTs,
    SetVideoStartTs(u64),
    Lock,
    LastVideoTs,
    Unlock,
    SampleRate,
    Planes,
    AudioSize,
}

#[derive(Clone, Debug, Default)]
struct Model {
    flags: u32,
    video_start_ts: u64,
    last_video_ts: u64,
    sample_rate: usize,
    planes: usize,
    audio_size: usize,
    locked: bool,
    ops: Vec<Op>,
}

impl PrepareAudioFields for Model {
    fn flags(&mut self) -> u32 {
        self.ops.push(Op::Flags);
        self.flags
    }
    fn video_start_ts(&mut self) -> u64 {
        self.ops.push(Op::VideoStartTs);
        self.video_start_ts
    }
    fn set_video_start_ts(&mut self, ts: u64) {
        assert!(self.locked, "video_start_ts written outside the pause lock");
        self.ops.push(Op::SetVideoStartTs(ts));
        self.video_start_ts = ts;
    }
    fn lock_pause(&mut self) {
        assert!(!self.locked, "pause lock taken twice");
        self.locked = true;
        self.ops.push(Op::Lock);
    }
    fn last_video_ts(&mut self) -> u64 {
        assert!(self.locked, "last_video_ts read outside the pause lock");
        self.ops.push(Op::LastVideoTs);
        self.last_video_ts
    }
    fn unlock_pause(&mut self) {
        assert!(self.locked, "pause unlocked without the lock");
        self.locked = false;
        self.ops.push(Op::Unlock);
    }
    fn sample_rate(&mut self) -> usize {
        self.ops.push(Op::SampleRate);
        self.sample_rate
    }
    fn planes(&mut self) -> usize {
        self.ops.push(Op::Planes);
        self.planes
    }
    fn audio_size(&mut self) -> usize {
        self.ops.push(Op::AudioSize);
        self.audio_size
    }
}

/// Plane `i` of a packet: an address never dereferenced.
fn plane(i: usize) -> *mut u8 {
    ptr::without_provenance_mut(0x1000_0000 + i * 0x10_0000)
}

fn packet(timestamp: u64, frames: u32) -> AudioData {
    AudioData {
        data: core::array::from_fn(plane),
        frames,
        timestamp,
    }
}

/// A `new` the call must not touch unless it writes the whole packet.
fn sentinel() -> AudioData {
    AudioData {
        data: [ptr::without_provenance_mut(0xdead); MAX_AV_PLANES],
        frames: 0xdead,
        timestamp: 0xdead_beef,
    }
}

fn output(video_start_ts: u64) -> Model {
    Model {
        flags: VIDEO,
        video_start_ts,
        sample_rate: 48_000,
        planes: 2,
        audio_size: 4,
        ..Model::default()
    }
}

fn run(m: &mut Model, old: &AudioData) -> (bool, AudioData) {
    m.ops.clear();
    let mut new = sentinel();
    let kept = prepare_audio(m, old, &mut new);
    assert!(!m.locked, "pause lock left held");
    (kept, new)
}

/// The accesses of the cut path after the drop test: the cut, the second
/// conversion, each plane and the loop's end.
fn cut_ops(planes: usize) -> Vec<Op> {
    let mut ops = vec![Op::VideoStartTs, Op::SampleRate];
    for _ in 0..planes {
        ops.extend([Op::Planes, Op::AudioSize]);
    }
    ops.push(Op::Planes);
    ops
}

#[test]
fn passthrough_without_video_flag() {
    for flags in [0, 2, 4, !VIDEO] {
        for video_start_ts in [0, 5, u64::MAX] {
            let mut m = output(video_start_ts);
            m.flags = flags;
            m.last_video_ts = 77;
            let old = packet(3, 1024);
            let (kept, new) = run(&mut m, &old);
            assert!(kept);
            assert_eq!(new, old);
            // No pause read, no write to video_start_ts.
            assert_eq!(m.ops, [Op::Flags]);
            assert_eq!(m.video_start_ts, video_start_ts);
        }
    }
}

#[test]
fn unset_video_start_is_filled_once_and_kept() {
    let mut m = output(0);
    m.last_video_ts = 500;
    let old = packet(1000, 1024);
    let (kept, new) = run(&mut m, &old);
    assert!(kept);
    assert_eq!(new, old);
    assert_eq!(m.video_start_ts, 500);
    assert_eq!(
        m.ops,
        [
            Op::Flags,
            Op::VideoStartTs,
            Op::Lock,
            Op::LastVideoTs,
            Op::SetVideoStartTs(500),
            Op::Unlock,
            Op::VideoStartTs,
            Op::VideoStartTs,
        ]
    );

    // Set now: the pause data is not read again, even when it moves.
    m.last_video_ts = 900;
    let (kept, new) = run(&mut m, &old);
    assert!(kept);
    assert_eq!(new, old);
    assert_eq!(m.video_start_ts, 500);
    assert_eq!(
        m.ops,
        [
            Op::Flags,
            Op::VideoStartTs,
            Op::VideoStartTs,
            Op::VideoStartTs
        ]
    );
}

#[test]
fn both_unset_drops_without_writing_new() {
    let mut m = output(0);
    let old = packet(1000, 1024);
    let (kept, new) = run(&mut m, &old);
    assert!(!kept);
    assert_eq!(new, sentinel());
    assert_eq!(m.video_start_ts, 0);
    assert_eq!(
        m.ops,
        [
            Op::Flags,
            Op::VideoStartTs,
            Op::Lock,
            Op::LastVideoTs,
            Op::SetVideoStartTs(0),
            Op::Unlock,
            Op::VideoStartTs,
        ]
    );
}

#[test]
fn packet_wholly_before_video_is_dropped() {
    // 1024 frames at 48 kHz: 21333333 ns.
    let duration = 21_333_333u64;
    for (timestamp, video_start_ts) in [
        (1_000, 1_000 + duration),
        (1_000, 1_000 + duration + 1),
        (1, u64::MAX),
    ] {
        let mut m = output(video_start_ts);
        let old = packet(timestamp, 1024);
        let (kept, new) = run(&mut m, &old);
        assert!(!kept, "{timestamp} {video_start_ts}");
        // The copy is made before the drop test, as in C.
        assert_eq!(new, old);
        assert_eq!(m.video_start_ts, video_start_ts);
        assert_eq!(
            m.ops,
            [
                Op::Flags,
                Op::VideoStartTs,
                Op::VideoStartTs,
                Op::VideoStartTs,
                Op::SampleRate,
                Op::VideoStartTs,
            ]
        );
    }
}

#[test]
fn straddling_packet_has_its_front_cut() {
    // 10 ms of a 21.3 ms packet: 480 frames at 48 kHz.
    let mut m = output(1_000 + 10_000_000);
    let old = packet(1_000, 1024);
    let (kept, new) = run(&mut m, &old);
    assert!(kept);
    assert_eq!(new.timestamp, 1_000 + 10_000_000);
    assert_eq!(new.frames, 1024 - 480);
    for (i, &data) in new.data.iter().enumerate().take(MAX_AV_PLANES) {
        let moved = if i < 2 { 480 * 4 } else { 0 };
        assert_eq!(data, plane(i).wrapping_add(moved), "plane {i}");
    }
    let mut ops = vec![
        Op::Flags,
        Op::VideoStartTs,
        Op::VideoStartTs,
        Op::VideoStartTs,
        Op::SampleRate,
        Op::VideoStartTs,
    ];
    ops.extend(cut_ops(2));
    assert_eq!(m.ops, ops);
}

#[test]
fn every_plane_count_moves_only_its_planes() {
    for planes in 0..=MAX_AV_PLANES {
        let mut m = output(1_000 + 10_000_000);
        m.planes = planes;
        m.audio_size = 2;
        let old = packet(1_000, 1024);
        let (kept, new) = run(&mut m, &old);
        assert!(kept);
        for (i, &data) in new.data.iter().enumerate().take(MAX_AV_PLANES) {
            let moved = if i < planes { 480 * 2 } else { 0 };
            assert_eq!(data, plane(i).wrapping_add(moved), "{planes}: plane {i}");
        }
        assert_eq!(m.ops[6..], cut_ops(planes)[..], "{planes}");
    }
}

#[test]
fn cut_reads_rate_and_size_where_c_does() {
    // 44.1 kHz, 1 ms cut: 44 frames (rounded down), 8-byte samples.
    let mut m = output(2_000_000 + 1_000_000);
    m.sample_rate = 44_100;
    m.audio_size = 8;
    m.planes = 1;
    let old = packet(2_000_000, 1024);
    let (kept, new) = run(&mut m, &old);
    assert!(kept);
    assert_eq!(new.timestamp, 3_000_000);
    assert_eq!(new.frames, 1024 - 44);
    assert_eq!(new.data[0], plane(0).wrapping_add(44 * 8));
    assert_eq!(new.data[1], plane(1));
    assert_eq!(m.ops.iter().filter(|op| **op == Op::SampleRate).count(), 2);
}

#[test]
fn packet_at_or_after_video_start_passes_unchanged() {
    for (timestamp, video_start_ts) in [(5_000, 5_000), (5_001, 5_000), (u64::MAX, 1)] {
        let mut m = output(video_start_ts);
        let old = packet(timestamp, 1024);
        let (kept, new) = run(&mut m, &old);
        assert!(kept);
        assert_eq!(new, old);
        assert_eq!(
            m.ops,
            [
                Op::Flags,
                Op::VideoStartTs,
                Op::VideoStartTs,
                Op::VideoStartTs
            ]
        );
    }
}

/// The C on exact arithmetic: the result, `new`, the video start after and
/// the accesses.
fn expected(m: &Model, old: &AudioData) -> (bool, AudioData, u64, Vec<Op>) {
    let mut ops = vec![Op::Flags];
    if m.flags & VIDEO == 0 {
        return (true, *old, m.video_start_ts, ops);
    }
    let mut video = m.video_start_ts;
    ops.push(Op::VideoStartTs);
    if video == 0 {
        video = m.last_video_ts;
        ops.extend([
            Op::Lock,
            Op::LastVideoTs,
            Op::SetVideoStartTs(video),
            Op::Unlock,
        ]);
    }
    ops.push(Op::VideoStartTs);
    if video == 0 {
        return (false, sentinel(), video, ops);
    }
    let mut new = *old;
    ops.push(Op::VideoStartTs);
    if old.timestamp >= video {
        return (true, new, video, ops);
    }
    ops.extend([Op::SampleRate, Op::VideoStartTs]);
    let rate = m.sample_rate as u128;
    let duration = (u128::from(old.frames) * NS / rate) as u64;
    if old.timestamp.wrapping_add(duration) <= video {
        return (false, new, video, ops);
    }
    let cut_ns = video - old.timestamp;
    new.timestamp = video;
    let cut_frames = (u128::from(cut_ns) * rate / NS) as u64;
    for data in new.data.iter_mut().take(m.planes) {
        *data = data.wrapping_add(m.audio_size * cut_frames as usize);
    }
    new.frames = old.frames - cut_frames as u32;
    ops.extend(cut_ops(m.planes));
    (true, new, video, ops)
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn any_output_and_packet_match_the_c_model(
        video_flag in any::<bool>(),
        other_flags in any::<u32>(),
        video_start_ts in prop_oneof![Just(0u64), 1u64..1_000_000_000, any::<u64>()],
        last_video_ts in prop_oneof![Just(0u64), 1u64..1_000_000_000, any::<u64>()],
        timestamp in prop_oneof![0u64..1_000_000_000, any::<u64>()],
        frames in prop_oneof![Just(0u32), 1u32..4096, any::<u32>()],
        sample_rate in prop_oneof![Just(48_000usize), Just(44_100usize), 1usize..400_000],
        planes in 0..=MAX_AV_PLANES,
        audio_size in 1usize..=8,
    ) {
        let mut m = Model {
            flags: (other_flags & !VIDEO) | u32::from(video_flag),
            video_start_ts,
            last_video_ts,
            sample_rate,
            planes,
            audio_size,
            ..Model::default()
        };
        let old = packet(timestamp, frames);
        let (kept_c, new_c, video_c, ops_c) = expected(&m, &old);
        let (kept, new) = run(&mut m, &old);
        prop_assert_eq!(kept, kept_c);
        prop_assert_eq!(new, new_c);
        prop_assert_eq!(m.video_start_ts, video_c);
        prop_assert_eq!(&m.ops, &ops_c);
    }
}
