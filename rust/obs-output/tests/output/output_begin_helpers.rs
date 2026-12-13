//! Tier 1 for `obs_output::output_begin_helpers` (#6713): `pair_encoders()`
//! and `calculate_batch_size()` on a model output with model encoders, the
//! order of every lock, read, weak reference, push and store, and the log.
use obs_output::output_begin::{audio_interval, batch_size, video_interval};
use obs_output::output_begin_helpers::{BeginHelpers, calculate_batch_size, pair_encoders};
use obs_output::output_pause::{MAX_AUDIO_ENCODERS, MAX_VIDEO_ENCODERS};
use proptest::prelude::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Enc {
    active: bool,
    /// The weak references pushed onto `paired_encoders` (the encoder they
    /// name), after `pre_paired` earlier ones (`usize::MAX`).
    paired: Vec<usize>,
    divisor: u32,
    sample_rate: u32,
    frame_size: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    First,
    Lock(usize),
    Unlock(usize),
    Weak(usize),
    Push(usize, usize),
    SetBatch(usize),
    VideoInfo,
    Divisor(usize),
    Rate(usize),
    Frame(usize),
    Log(usize),
}

#[derive(Debug, Default)]
struct Model {
    video: [Option<usize>; MAX_VIDEO_ENCODERS],
    audio: [Option<usize>; MAX_AUDIO_ENCODERS],
    encoders: Vec<Enc>,
    /// The video slot read after `get_first_video_encoder_index()`, when it
    /// changed in between.
    late_video: Option<Option<usize>>,
    fps: (u32, u32),
    batch: usize,
    held: Vec<usize>,
    calls: Vec<Call>,
    /// Reads or writes of an encoder's pairing state while not held.
    unlocked_access: usize,
}

impl Model {
    fn new() -> Self {
        Self {
            fps: (30, 1),
            batch: 77,
            ..Self::default()
        }
    }

    fn add(&mut self, enc: Enc) -> usize {
        self.encoders.push(enc);
        self.encoders.len() - 1
    }

    fn audio_enc(&mut self, sample_rate: u32, frame_size: usize) -> usize {
        self.add(Enc {
            sample_rate,
            frame_size,
            ..Enc::default()
        })
    }

    fn video_enc(&mut self, divisor: u32) -> usize {
        self.add(Enc {
            divisor,
            ..Enc::default()
        })
    }

    fn check_held(&mut self, e: usize) {
        if !self.held.contains(&e) {
            self.unlocked_access += 1;
        }
    }

    fn locks(&self) -> Vec<Call> {
        self.calls
            .iter()
            .filter(|c| matches!(c, Call::Lock(_) | Call::Unlock(_)))
            .copied()
            .collect()
    }
}

impl BeginHelpers for Model {
    type Encoder = usize;
    type Weak = usize;
    fn video_encoder(&mut self, slot: usize) -> Option<usize> {
        if self.calls.last() == Some(&Call::First)
            && let Some(late) = self.late_video.take()
        {
            return late;
        }
        self.video[slot]
    }
    fn audio_encoder(&mut self, slot: usize) -> Option<usize> {
        self.audio[slot]
    }
    fn first_video_encoder_index(&mut self) -> Option<usize> {
        self.calls.push(Call::First);
        self.video.iter().position(Option::is_some)
    }
    fn lock(&mut self, e: usize) {
        assert!(!self.held.contains(&e), "{e} locked twice");
        self.held.push(e);
        self.calls.push(Call::Lock(e));
    }
    fn unlock(&mut self, e: usize) {
        assert_eq!(self.held.pop(), Some(e), "unlock out of order");
        self.calls.push(Call::Unlock(e));
    }
    fn active(&mut self, e: usize) -> bool {
        self.check_held(e);
        self.encoders[e].active
    }
    fn paired_count(&mut self, e: usize) -> usize {
        self.check_held(e);
        self.encoders[e].paired.len()
    }
    fn weak(&mut self, e: usize) -> usize {
        self.calls.push(Call::Weak(e));
        e
    }
    fn push_paired(&mut self, e: usize, weak: usize) {
        self.check_held(e);
        self.calls.push(Call::Push(e, weak));
        self.encoders[e].paired.push(weak);
    }
    fn set_batch_size(&mut self, size: usize) {
        self.calls.push(Call::SetBatch(size));
        self.batch = size;
    }
    fn video_info(&mut self) -> (u32, u32) {
        self.calls.push(Call::VideoInfo);
        self.fps
    }
    fn frame_rate_divisor(&mut self, e: usize) -> u32 {
        self.calls.push(Call::Divisor(e));
        self.encoders[e].divisor
    }
    fn sample_rate(&mut self, e: usize) -> u32 {
        self.calls.push(Call::Rate(e));
        self.encoders[e].sample_rate
    }
    fn frame_size(&mut self, e: usize) -> usize {
        self.calls.push(Call::Frame(e));
        self.encoders[e].frame_size
    }
    fn log_batch_size(&mut self) {
        self.calls.push(Call::Log(self.batch));
    }
}

/// A video encoder in slot 0 and audio encoders in slots 0 and 1.
fn av() -> Model {
    let mut m = Model::new();
    let v = m.video_enc(1);
    let a0 = m.audio_enc(48_000, 1024);
    let a1 = m.audio_enc(44_100, 1024);
    m.video[0] = Some(v);
    m.audio[0] = Some(a0);
    m.audio[1] = Some(a1);
    m
}

// pair_encoders()

#[test]
fn pair_without_a_video_encoder_locks_nothing() {
    let mut m = Model::new();
    let a = m.audio_enc(48_000, 1024);
    m.audio[0] = Some(a);
    pair_encoders(&mut m);
    assert_eq!(m.calls, [Call::First]);
    assert!(m.encoders[a].paired.is_empty());
}

#[test]
fn pair_with_an_active_video_encoder_locks_only_it() {
    let mut m = av();
    m.encoders[0].active = true;
    pair_encoders(&mut m);
    assert_eq!(m.calls, [Call::First, Call::Lock(0), Call::Unlock(0)]);
    assert!(m.encoders.iter().all(|e| e.paired.is_empty()));
    assert_eq!(m.unlocked_access, 0);
}

#[test]
fn pair_with_one_audio_encoder() {
    let mut m = Model::new();
    let v = m.video_enc(1);
    let a = m.audio_enc(48_000, 1024);
    m.video[3] = Some(v);
    m.audio[2] = Some(a);
    pair_encoders(&mut m);
    assert_eq!(
        m.calls,
        [
            Call::First,
            Call::Lock(v),
            Call::Lock(a),
            Call::Weak(a),
            Call::Weak(v),
            Call::Push(v, a),
            Call::Push(a, v),
            Call::Unlock(a),
            Call::Unlock(v),
        ]
    );
    assert_eq!(m.encoders[v].paired, [a]);
    assert_eq!(m.encoders[a].paired, [v]);
    assert_eq!(m.unlocked_access, 0);
    assert!(m.held.is_empty());
}

#[test]
fn pair_with_two_audio_encoders_in_slot_order() {
    let mut m = av();
    pair_encoders(&mut m);
    assert_eq!(
        m.locks(),
        [
            Call::Lock(0),
            Call::Lock(1),
            Call::Unlock(1),
            Call::Lock(2),
            Call::Unlock(2),
            Call::Unlock(0),
        ]
    );
    assert_eq!(m.encoders[0].paired, [1, 2]);
    assert_eq!(m.encoders[1].paired, [0]);
    assert_eq!(m.encoders[2].paired, [0]);
    assert_eq!(m.unlocked_access, 0);
}

#[test]
fn pair_skips_an_active_or_already_paired_audio_encoder() {
    for (active, pre_paired) in [(true, false), (false, true), (true, true)] {
        let mut m = av();
        m.encoders[1].active = active;
        if pre_paired {
            m.encoders[1].paired.push(usize::MAX);
        }
        pair_encoders(&mut m);
        // Slot 0's encoder is still locked and unlocked, but not paired.
        assert_eq!(
            m.locks(),
            [
                Call::Lock(0),
                Call::Lock(1),
                Call::Unlock(1),
                Call::Lock(2),
                Call::Unlock(2),
                Call::Unlock(0),
            ],
            "{active} {pre_paired}"
        );
        assert!(!m.calls.contains(&Call::Weak(1)));
        assert_eq!(m.encoders[0].paired, [2]);
        assert_eq!(
            m.encoders[1].paired,
            if pre_paired { vec![usize::MAX] } else { vec![] }
        );
        assert_eq!(m.encoders[2].paired, [0]);
    }
}

#[test]
fn pair_with_the_video_encoder_only() {
    let mut m = Model::new();
    let v = m.video_enc(1);
    m.video[0] = Some(v);
    pair_encoders(&mut m);
    assert_eq!(m.calls, [Call::First, Call::Lock(v), Call::Unlock(v)]);
}

#[test]
fn pair_uses_the_first_video_slot() {
    let mut m = av();
    let late = m.video_enc(2);
    m.video[0] = None;
    m.video[2] = Some(late);
    m.video[5] = Some(0);
    pair_encoders(&mut m);
    assert_eq!(m.calls[1], Call::Lock(late));
    assert_eq!(m.encoders[late].paired, [1, 2]);
    assert!(m.encoders[0].paired.is_empty());
}

/// Intentional difference: the first video slot emptied after the index
/// lookup (the C locks NULL there and crashes) pairs nothing.
#[test]
fn a_first_slot_emptied_after_the_lookup_pairs_nothing() {
    let mut m = av();
    m.late_video = Some(None);
    pair_encoders(&mut m);
    assert_eq!(m.calls, [Call::First]);
    assert!(m.encoders.iter().all(|e| e.paired.is_empty()));
}

// calculate_batch_size()

#[test]
fn batch_size_with_video_and_audio() {
    let mut m = av();
    calculate_batch_size(&mut m);
    let intervals = [
        video_interval(30, 1, 1),
        audio_interval(48_000, 1024),
        audio_interval(44_100, 1024),
    ];
    let size = batch_size(&intervals);
    assert_eq!(size, 2 + 3 + 2, "33.3 ms video, 21.3 and 23.2 ms audio");
    assert_eq!(
        m.calls,
        [
            Call::SetBatch(0),
            Call::VideoInfo,
            Call::Divisor(0),
            Call::Rate(1),
            Call::Frame(1),
            Call::Rate(2),
            Call::Frame(2),
            Call::SetBatch(size),
            Call::Log(size),
        ]
    );
    assert_eq!(m.batch, size);
}

#[test]
fn batch_size_with_video_only() {
    let mut m = Model::new();
    let a = m.video_enc(1);
    let b = m.video_enc(2);
    m.video[1] = Some(a);
    m.video[7] = Some(b);
    m.fps = (60, 1);
    calculate_batch_size(&mut m);
    let size = batch_size(&[video_interval(60, 1, 1), video_interval(60, 1, 2)]);
    assert_eq!(size, 4 + 2);
    assert_eq!(
        m.calls,
        [
            Call::SetBatch(0),
            Call::VideoInfo,
            Call::Divisor(a),
            Call::Divisor(b),
            Call::SetBatch(size),
            Call::Log(size),
        ]
    );
}

#[test]
fn batch_size_with_audio_only() {
    let mut m = Model::new();
    let a = m.audio_enc(48_000, 1024);
    m.audio[5] = Some(a);
    calculate_batch_size(&mut m);
    assert_eq!(
        m.calls,
        [
            Call::SetBatch(0),
            Call::VideoInfo,
            Call::Rate(a),
            Call::Frame(a),
            Call::SetBatch(2),
            Call::Log(2),
        ]
    );
    assert_eq!(m.batch, 2);
}

#[test]
fn batch_size_without_encoders_is_zero() {
    let mut m = Model::new();
    calculate_batch_size(&mut m);
    assert_eq!(
        m.calls,
        [
            Call::SetBatch(0),
            Call::VideoInfo,
            Call::SetBatch(0),
            Call::Log(0),
        ]
    );
    assert_eq!(m.batch, 0);
}

#[test]
fn batch_size_with_every_slot_filled() {
    let mut m = Model::new();
    for slot in 0..MAX_VIDEO_ENCODERS {
        let e = m.video_enc(1);
        m.video[slot] = Some(e);
    }
    for slot in 0..MAX_AUDIO_ENCODERS {
        let e = m.audio_enc(48_000, 1024);
        m.audio[slot] = Some(e);
    }
    calculate_batch_size(&mut m);
    let mut intervals = vec![video_interval(30, 1, 1); MAX_VIDEO_ENCODERS];
    intervals.extend([audio_interval(48_000, 1024); MAX_AUDIO_ENCODERS]);
    assert_eq!(m.batch, batch_size(&intervals));
    assert_eq!(m.calls.last(), Some(&Call::Log(m.batch)));
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    })]
    /// Any slots of distinct encoders and any states: locks balance in
    /// reverse order, every pairing read and push is under its lock, each
    /// pairing is mutual, and the batch size is the decision's.
    #[test]
    fn pair_and_batch_on_any_output(
        slots in Just((0..16usize).collect::<Vec<_>>()).prop_shuffle(),
        filled in 0u8..,
        active in prop::array::uniform6(any::<bool>()),
        pre in prop::array::uniform6(0usize..3),
        divisor in prop::array::uniform6(1u32..4),
        rate in prop::array::uniform6(prop_oneof![Just(44_100u32), Just(48_000u32), 8_000u32..192_000]),
        frame in prop::array::uniform6(1usize..4096),
        fps_num in 1u32..240,
        fps_den in 1u32..1001,
    ) {
        let mut m = Model::new();
        m.fps = (fps_num, fps_den);
        for e in 0..6 {
            m.add(Enc {
                active: active[e],
                paired: vec![usize::MAX; pre[e]],
                divisor: divisor[e],
                sample_rate: rate[e],
                frame_size: frame[e],
            });
        }
        for (e, &slot) in slots.iter().take(6).enumerate() {
            if filled & (1 << e) != 0 {
                if slot < MAX_VIDEO_ENCODERS {
                    m.video[slot] = Some(e);
                } else {
                    m.audio[slot - MAX_VIDEO_ENCODERS] = Some(e);
                }
            }
        }
        let before = m.encoders.clone();
        pair_encoders(&mut m);
        prop_assert!(m.held.is_empty());
        prop_assert_eq!(m.unlocked_access, 0);
        let first = m.video.iter().flatten().next().copied();
        let mut expected = before.clone();
        if let Some(v) = first.filter(|&v| !before[v].active) {
            for a in m.audio.iter().flatten().copied() {
                if !before[a].active && before[a].paired.is_empty() {
                    expected[v].paired.push(a);
                    expected[a].paired.push(v);
                }
            }
        }
        prop_assert_eq!(&m.encoders, &expected);

        m.calls.clear();
        calculate_batch_size(&mut m);
        let mut intervals = Vec::new();
        for v in m.video.iter().flatten() {
            intervals.push(video_interval(fps_num, fps_den, divisor[*v]));
        }
        for a in m.audio.iter().flatten() {
            intervals.push(audio_interval(rate[*a], frame[*a]));
        }
        let size = batch_size(&intervals);
        prop_assert_eq!(m.batch, size);
        prop_assert_eq!(m.calls.first(), Some(&Call::SetBatch(0)));
        prop_assert_eq!(m.calls.last(), Some(&Call::Log(size)));
    }
}
