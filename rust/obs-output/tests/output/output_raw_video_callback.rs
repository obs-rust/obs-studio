//! Tier 1 (#6734): `default_raw_video_callback()` on a recording model of
//! its steps. A paused frame makes no further call and is not counted; an
//! unpaused frame with capture active is delivered once inside the profiler
//! bracket (the end gets the begin's start), then counted; with capture
//! inactive it is not delivered but is still counted; the pause check sees
//! the frame's timestamp. A proptest runs any answer of the pause check,
//! the active check and the profiler over a model of the C.
use obs_output::output_raw_video_callback::{RawVideoCallbackFields, raw_video_callback};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Timestamp,
    PauseCheck(u64),
    DataActive,
    ProfilerBegin,
    RawVideo { total_frames: u64, in_bracket: bool },
    ProfilerEnd(u64),
    Count,
}

#[derive(Clone, Debug, Default)]
struct Model {
    timestamp: u64,
    paused: bool,
    active: bool,
    start: u64,
    in_bracket: bool,
    total_frames: u64,
    ops: Vec<Op>,
}

impl RawVideoCallbackFields for Model {
    fn frame_timestamp(&mut self) -> u64 {
        self.ops.push(Op::Timestamp);
        self.timestamp
    }
    fn pause_check(&mut self, timestamp: u64) -> bool {
        self.ops.push(Op::PauseCheck(timestamp));
        self.paused
    }
    fn data_active(&mut self) -> bool {
        self.ops.push(Op::DataActive);
        self.active
    }
    fn profiler_begin(&mut self) -> u64 {
        assert!(!self.in_bracket, "profiler begun twice");
        self.ops.push(Op::ProfilerBegin);
        self.in_bracket = true;
        self.start
    }
    fn raw_video(&mut self) {
        self.ops.push(Op::RawVideo {
            total_frames: self.total_frames,
            in_bracket: self.in_bracket,
        });
    }
    fn profiler_end(&mut self, start: u64) {
        assert!(self.in_bracket, "profiler ended without a begin");
        self.ops.push(Op::ProfilerEnd(start));
        self.in_bracket = false;
    }
    fn count_frame(&mut self) {
        self.ops.push(Op::Count);
        self.total_frames += 1;
    }
}

fn model(timestamp: u64, paused: bool, active: bool, start: u64) -> Model {
    Model {
        timestamp,
        paused,
        active,
        start,
        total_frames: 7,
        ..Model::default()
    }
}

/// The C, step by step.
fn expected(m: &Model) -> (Vec<Op>, u64) {
    let mut ops = vec![Op::Timestamp, Op::PauseCheck(m.timestamp)];
    if m.paused {
        return (ops, m.total_frames);
    }
    ops.push(Op::DataActive);
    if m.active {
        ops.push(Op::ProfilerBegin);
        ops.push(Op::RawVideo {
            total_frames: m.total_frames,
            in_bracket: true,
        });
        ops.push(Op::ProfilerEnd(m.start));
    }
    ops.push(Op::Count);
    (ops, m.total_frames + 1)
}

#[test]
fn paused_frame_makes_no_further_call_and_is_not_counted() {
    let mut m = model(1_000, true, true, 55);
    raw_video_callback(&mut m);
    assert_eq!(m.ops, [Op::Timestamp, Op::PauseCheck(1_000)]);
    assert_eq!(m.total_frames, 7);
}

#[test]
fn active_frame_is_delivered_inside_the_profiler_then_counted() {
    let mut m = model(2_000, false, true, 55);
    raw_video_callback(&mut m);
    assert_eq!(
        m.ops,
        [
            Op::Timestamp,
            Op::PauseCheck(2_000),
            Op::DataActive,
            Op::ProfilerBegin,
            Op::RawVideo {
                total_frames: 7,
                in_bracket: true
            },
            Op::ProfilerEnd(55),
            Op::Count,
        ]
    );
    assert_eq!(m.total_frames, 8);
    assert!(!m.in_bracket);
}

#[test]
fn profiler_off_still_brackets_the_call_with_start_zero() {
    let mut m = model(3, false, true, 0);
    raw_video_callback(&mut m);
    assert!(m.ops.contains(&Op::ProfilerEnd(0)));
    assert_eq!(m.total_frames, 8);
}

#[test]
fn inactive_frame_is_not_delivered_but_is_counted() {
    let mut m = model(4_000, false, false, 55);
    raw_video_callback(&mut m);
    assert_eq!(
        m.ops,
        [
            Op::Timestamp,
            Op::PauseCheck(4_000),
            Op::DataActive,
            Op::Count
        ]
    );
    assert_eq!(m.total_frames, 8);
}

#[test]
fn pause_check_sees_the_frame_timestamp() {
    for ts in [0, 1, u64::MAX] {
        let mut m = model(ts, true, false, 0);
        raw_video_callback(&mut m);
        assert_eq!(m.ops.get(1), Some(&Op::PauseCheck(ts)));
    }
}

#[test]
fn frames_accumulate_over_calls() {
    let mut m = model(10, false, true, 9);
    for _ in 0..3 {
        raw_video_callback(&mut m);
    }
    assert_eq!(m.total_frames, 10);
    m.paused = true;
    raw_video_callback(&mut m);
    assert_eq!(m.total_frames, 10);
}

proptest! {
    #[test]
    fn matches_a_model_of_the_c(
        timestamp in any::<u64>(),
        paused in any::<bool>(),
        active in any::<bool>(),
        start in prop_oneof![Just(0u64), any::<u64>()],
    ) {
        let mut m = model(timestamp, paused, active, start);
        let (ops, total) = expected(&m);
        raw_video_callback(&mut m);
        prop_assert_eq!(m.ops, ops);
        prop_assert_eq!(m.total_frames, total);
    }
}
