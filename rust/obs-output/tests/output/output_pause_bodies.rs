//! Tier 1 for `obs_output::output_pause_bodies` (#6710): the encoded and raw
//! pause bodies on a model output with model encoders and pause records,
//! the order of every lock, clock read and write, and all or nothing.
use obs_output::output_pause::{MAX_AUDIO_ENCODERS, MAX_VIDEO_ENCODERS, closest_ts};
use obs_output::output_pause_bodies::{PauseBodies, Record, encoded_pause, raw_pause};
use proptest::prelude::*;

/// 30 fps.
const INTERVAL: u64 = 33_333_333;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Rec {
    last_video_ts: u64,
    ts_start: u64,
    ts_end: u64,
    ts_offset: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Lock(Record<usize>),
    Unlock(Record<usize>),
    FirstIndex,
    Interval,
    Now,
    LastVideoTs(Record<usize>),
    SetStart(Record<usize>, u64),
    SetEnd(Record<usize>, u64),
    SetOffset(Record<usize>, u64),
    SetPaused(usize, bool),
}

/// Encoders are indexes into `encoders` (their id is the index plus one).
#[derive(Debug, Default)]
struct Model {
    video: [Option<usize>; MAX_VIDEO_ENCODERS],
    audio: [Option<usize>; MAX_AUDIO_ENCODERS],
    /// Each encoder's record and `paused`.
    encoders: Vec<(Rec, bool)>,
    output: Rec,
    /// The video slots as `get_first_video_encoder_index()` reads them, when
    /// they changed after the copy.
    live_video: Option<[Option<usize>; MAX_VIDEO_ENCODERS]>,
    interval: u64,
    now: u64,
    held: Vec<Record<usize>>,
    calls: Vec<Call>,
    /// Field reads or writes on a record not held.
    unlocked_access: usize,
}

impl Model {
    fn new() -> Self {
        Self {
            interval: INTERVAL,
            now: 10 * INTERVAL + 5,
            ..Self::default()
        }
    }

    fn add(&mut self, rec: Rec) -> usize {
        self.encoders.push((rec, false));
        self.encoders.len() - 1
    }

    fn rec(&mut self, record: Record<usize>) -> &mut Rec {
        if !self.held.contains(&record) {
            self.unlocked_access += 1;
        }
        match record {
            Record::Encoder(e) => &mut self.encoders[e].0,
            Record::Output => &mut self.output,
        }
    }
}

impl PauseBodies for Model {
    type Encoder = usize;
    fn video_encoder(&mut self, slot: usize) -> Option<usize> {
        self.video[slot]
    }
    fn audio_encoder(&mut self, slot: usize) -> Option<usize> {
        self.audio[slot]
    }
    fn encoder_id(&self, encoder: usize) -> usize {
        encoder + 1
    }
    fn lock(&mut self, record: Record<usize>) {
        assert!(!self.held.contains(&record), "{record:?} locked twice");
        self.held.push(record);
        self.calls.push(Call::Lock(record));
    }
    fn unlock(&mut self, record: Record<usize>) {
        assert_eq!(self.held.pop(), Some(record), "unlock out of order");
        self.calls.push(Call::Unlock(record));
    }
    fn first_video_encoder_index(&mut self) -> Option<usize> {
        self.calls.push(Call::FirstIndex);
        let slots = self.live_video.unwrap_or(self.video);
        slots.iter().position(Option::is_some)
    }
    fn frame_interval(&mut self) -> u64 {
        self.calls.push(Call::Interval);
        self.interval
    }
    fn now(&mut self) -> u64 {
        self.calls.push(Call::Now);
        self.now
    }
    fn last_video_ts(&mut self, record: Record<usize>) -> u64 {
        self.calls.push(Call::LastVideoTs(record));
        self.rec(record).last_video_ts
    }
    fn ts_start(&mut self, record: Record<usize>) -> u64 {
        self.rec(record).ts_start
    }
    fn ts_end(&mut self, record: Record<usize>) -> u64 {
        self.rec(record).ts_end
    }
    fn ts_offset(&mut self, record: Record<usize>) -> u64 {
        self.rec(record).ts_offset
    }
    fn set_ts_start(&mut self, record: Record<usize>, ts: u64) {
        self.calls.push(Call::SetStart(record, ts));
        self.rec(record).ts_start = ts;
    }
    fn set_ts_end(&mut self, record: Record<usize>, ts: u64) {
        self.calls.push(Call::SetEnd(record, ts));
        self.rec(record).ts_end = ts;
    }
    fn set_ts_offset(&mut self, record: Record<usize>, ts: u64) {
        self.calls.push(Call::SetOffset(record, ts));
        self.rec(record).ts_offset = ts;
    }
    fn set_encoder_paused(&mut self, encoder: usize, paused: bool) {
        assert!(self.held.contains(&Record::Encoder(encoder)));
        self.calls.push(Call::SetPaused(encoder, paused));
        self.encoders[encoder].1 = paused;
    }
}

/// A video encoder in slot 0 and audio encoders in slots 0 and 1, all
/// with `last_video_ts` at frame 9.
fn av() -> Model {
    let mut m = Model::new();
    let last = Rec {
        last_video_ts: 9 * INTERVAL,
        ..Rec::default()
    };
    let v = m.add(last);
    let a0 = m.add(last);
    let a1 = m.add(last);
    m.video[0] = Some(v);
    m.audio[0] = Some(a0);
    m.audio[1] = Some(a1);
    m
}

fn expected_ts(m: &Model, last: u64) -> u64 {
    closest_ts(last, m.interval, m.now)
}

#[test]
fn encoded_pause_locks_checks_and_starts_every_encoder() {
    let mut m = av();
    let ts = expected_ts(&m, 9 * INTERVAL);
    assert!(encoded_pause(&mut m, true));
    let e = |i| Record::Encoder(i);
    assert_eq!(
        m.calls,
        [
            Call::Lock(e(0)),
            Call::Lock(e(1)),
            Call::Lock(e(2)),
            Call::FirstIndex,
            Call::Interval,
            Call::Now,
            Call::LastVideoTs(e(0)),
            Call::SetPaused(0, true),
            Call::SetStart(e(0), ts),
            Call::SetPaused(1, true),
            Call::SetStart(e(1), ts),
            Call::SetPaused(2, true),
            Call::SetStart(e(2), ts),
            Call::Unlock(e(2)),
            Call::Unlock(e(1)),
            Call::Unlock(e(0)),
        ]
    );
    assert!(m.encoders.iter().all(|(r, p)| *p && r.ts_start == ts));
    assert_eq!(m.unlocked_access, 0);
    assert!(m.held.is_empty());
}

#[test]
fn encoded_unpause_ends_every_pause_and_adds_its_length() {
    let mut m = av();
    for (rec, paused) in &mut m.encoders {
        rec.ts_start = 5 * INTERVAL;
        rec.ts_offset = 7;
        *paused = true;
    }
    let ts = expected_ts(&m, 9 * INTERVAL);
    assert!(encoded_pause(&mut m, false));
    for (i, (rec, paused)) in m.encoders.iter().enumerate() {
        assert!(!paused, "{i}");
        assert_eq!(rec.ts_end, ts);
        assert_eq!(rec.ts_offset, 7 + ts - 5 * INTERVAL);
    }
    let writes: Vec<_> = m
        .calls
        .iter()
        .filter(|c| {
            matches!(
                c,
                Call::SetPaused(..) | Call::SetEnd(..) | Call::SetOffset(..)
            )
        })
        .copied()
        .collect();
    let e = |i| Record::Encoder(i);
    let off = 7 + ts - 5 * INTERVAL;
    assert_eq!(
        writes,
        [
            Call::SetPaused(0, false),
            Call::SetEnd(e(0), ts),
            Call::SetOffset(e(0), off),
            Call::SetPaused(1, false),
            Call::SetEnd(e(1), ts),
            Call::SetOffset(e(1), off),
            Call::SetPaused(2, false),
            Call::SetEnd(e(2), ts),
            Call::SetOffset(e(2), off),
        ]
    );
    assert_eq!(m.unlocked_access, 0);
}

#[test]
fn encoded_pause_is_all_or_nothing() {
    for refusing in 0..3 {
        for pause in [true, false] {
            let mut m = av();
            for (i, (rec, _)) in m.encoders.iter_mut().enumerate() {
                // Every record can do the change but `refusing`.
                rec.ts_start = if pause { 0 } else { 3 };
                if i == refusing {
                    rec.ts_end = 4;
                }
            }
            let before: Vec<_> = m.encoders.clone();
            assert!(!encoded_pause(&mut m, pause), "{refusing} {pause}");
            assert_eq!(m.encoders, before);
            assert!(m.held.is_empty());
            assert!(!m.calls.iter().any(|c| matches!(
                c,
                Call::SetPaused(..) | Call::SetStart(..) | Call::SetEnd(..) | Call::SetOffset(..)
            )));
            assert_eq!(m.calls.last(), Some(&Call::Unlock(Record::Encoder(0))));
        }
    }
}

#[test]
fn an_ended_pause_is_not_ended_again() {
    // pause_can_stop() refuses an ended pause, so end_pause() only meets
    // records it can end; the encoded body never writes ts_end twice.
    let mut m = av();
    for (rec, _) in &mut m.encoders {
        rec.ts_start = 2;
        rec.ts_end = 3;
    }
    assert!(!encoded_pause(&mut m, false));
    assert!(m.encoders.iter().all(|(r, _)| r.ts_end == 3));
}

#[test]
fn no_video_encoder_fails_after_locking_the_audio_records() {
    let mut m = av();
    m.video[0] = None;
    assert!(!encoded_pause(&mut m, true));
    let e = |i| Record::Encoder(i);
    assert_eq!(
        m.calls,
        [
            Call::Lock(e(1)),
            Call::Lock(e(2)),
            Call::FirstIndex,
            Call::Unlock(e(2)),
            Call::Unlock(e(1)),
        ]
    );
    assert!(m.encoders.iter().all(|(r, p)| !p && r.ts_start == 0));
}

#[test]
fn the_pause_time_is_the_first_video_encoders() {
    let mut m = Model::new();
    let a = m.add(Rec {
        last_video_ts: 3 * INTERVAL,
        ..Rec::default()
    });
    let b = m.add(Rec {
        last_video_ts: 8 * INTERVAL + 11,
        ..Rec::default()
    });
    m.video[4] = Some(a);
    m.video[2] = Some(b);
    let ts = expected_ts(&m, 8 * INTERVAL + 11);
    assert!(encoded_pause(&mut m, true));
    assert!(m.calls.contains(&Call::LastVideoTs(Record::Encoder(b))));
    // Slot order: slot 2 (b) locks before slot 4 (a).
    assert_eq!(m.calls[0], Call::Lock(Record::Encoder(b)));
    assert_eq!(m.calls[1], Call::Lock(Record::Encoder(a)));
    assert_eq!(m.encoders[a].0.ts_start, ts);
    assert_eq!(m.encoders[b].0.ts_start, ts);
}

#[test]
fn one_encoder_in_two_slots_is_locked_and_updated_once() {
    let mut m = av();
    m.video[3] = Some(0);
    m.audio[4] = Some(1);
    assert!(encoded_pause(&mut m, true));
    let locks = m
        .calls
        .iter()
        .filter(|c| matches!(c, Call::Lock(_)))
        .count();
    assert_eq!(locks, 3);
    let starts = m
        .calls
        .iter()
        .filter(|c| matches!(c, Call::SetStart(..)))
        .count();
    assert_eq!(starts, 3);
}

/// Intentional difference: the first video slot emptied after the copy
/// (the C reads NULL there and crashes) fails the pause.
#[test]
fn a_first_slot_emptied_after_the_copy_fails() {
    let mut m = av();
    let late = m.add(Rec::default());
    m.video[1] = Some(late);
    // The copy has slot 0 empty; get_first_video_encoder_index() then
    // reads slot 0 filled again.
    m.video[0] = None;
    let mut live = m.video;
    live[0] = Some(0);
    m.live_video = Some(live);
    assert!(!encoded_pause(&mut m, true));
    assert!(m.encoders.iter().all(|(r, p)| !p && r.ts_start == 0));
    assert!(m.held.is_empty());
}

#[test]
fn raw_pause_and_unpause() {
    let mut m = Model::new();
    m.output.last_video_ts = 9 * INTERVAL;
    let ts = expected_ts(&m, 9 * INTERVAL);
    assert!(raw_pause(&mut m, true));
    let o = Record::Output;
    assert_eq!(
        m.calls,
        [
            Call::Lock(o),
            Call::Interval,
            Call::Now,
            Call::LastVideoTs(o),
            Call::SetStart(o, ts),
            Call::Unlock(o),
        ]
    );
    assert_eq!(m.output.ts_start, ts);

    m.calls.clear();
    m.now += 4 * INTERVAL;
    let end = expected_ts(&m, 9 * INTERVAL);
    m.output.ts_offset = 100;
    assert!(raw_pause(&mut m, false));
    assert_eq!(
        m.calls,
        [
            Call::Lock(o),
            Call::Interval,
            Call::Now,
            Call::LastVideoTs(o),
            Call::SetEnd(o, end),
            Call::SetOffset(o, 100 + end - ts),
            Call::Unlock(o),
        ]
    );
    assert_eq!(m.unlocked_access, 0);
}

#[test]
fn raw_record_refuses() {
    // Already started: no second pause; not started: no unpause; ended:
    // neither, until the encoders clear it.
    for (start, end, pause) in [(5, 0, true), (0, 0, false), (0, 6, true), (5, 6, false)] {
        let mut m = Model::new();
        m.output.ts_start = start;
        m.output.ts_end = end;
        let before = m.output;
        assert!(!raw_pause(&mut m, pause), "{start} {end} {pause}");
        assert_eq!(m.output, before);
        assert_eq!(m.calls.last(), Some(&Call::Unlock(Record::Output)));
        assert!(m.held.is_empty());
    }
}

#[test]
fn a_zero_frame_interval_takes_the_clock() {
    let mut m = Model::new();
    m.interval = 0;
    assert!(raw_pause(&mut m, true));
    assert_eq!(m.output.ts_start, m.now);
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    })]
    /// Any slots and records: locks balance in reverse order, every field
    /// access is under its lock, and either every locked record changed in
    /// the same way or none did.
    #[test]
    fn encoded_pause_is_balanced_and_atomic(
        video in prop::array::uniform10(prop::option::of(0usize..6)),
        audio in prop::array::uniform6(prop::option::of(0usize..6)),
        recs in prop::array::uniform6((0u64..3, 0u64..3, 0u64..1000, 0u64..1000)),
        pause in any::<bool>(),
        now in 0u64..1_000_000_000,
    ) {
        let mut m = Model::new();
        m.now = now;
        for (start, end, off, last) in recs {
            m.add(Rec { last_video_ts: last, ts_start: start, ts_end: end, ts_offset: off });
        }
        m.video = video;
        m.audio = audio;
        let before = m.encoders.clone();
        let ok = encoded_pause(&mut m, pause);
        prop_assert!(m.held.is_empty());
        prop_assert_eq!(m.unlocked_access, 0);
        let used: Vec<usize> = video.iter().chain(audio.iter()).flatten().copied().collect();
        if ok {
            prop_assert!(video.iter().any(Option::is_some));
            for &e in &used {
                prop_assert_eq!(m.encoders[e].1, pause);
            }
        } else {
            prop_assert_eq!(&m.encoders, &before);
        }
        for (e, (now, then)) in m.encoders.iter().zip(&before).enumerate() {
            if !used.contains(&e) {
                prop_assert_eq!(now, then);
            }
        }
    }
}
