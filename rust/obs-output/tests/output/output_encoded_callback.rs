//! Tier 1 (#6740): `default_encoded_callback()` on a recording model of its
//! steps. An inactive output makes no call and leaves the packet alone; an
//! active one gets the track index before delivery, the delivered flag
//! before the call, the call once inside the profiler bracket (the end gets
//! the begin's start), then the count for a video packet only; a delayed
//! packet is released last, delivered or not. A proptest runs any answer of
//! the active check, the packet type, the delay and the profiler over a
//! model of the C.
use obs_output::output_encoded_callback::{EncodedCallbackFields, encoded_callback};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    DataActive,
    SetTrackIndex,
    MarkDelivered,
    ProfilerBegin,
    EncodedPacket {
        delivered: bool,
        track_set: bool,
        in_bracket: bool,
    },
    ProfilerEnd(u64),
    IsVideo,
    Count,
    DelayActive,
    Release,
}

#[derive(Clone, Debug, Default)]
struct Model {
    active: bool,
    video: bool,
    delay: bool,
    start: u64,
    track_set: bool,
    delivered: bool,
    in_bracket: bool,
    released: bool,
    total_frames: u64,
    ops: Vec<Op>,
}

impl Model {
    fn push(&mut self, op: Op) {
        assert!(!self.released, "{op:?} after the packet was released");
        self.ops.push(op);
    }
}

impl EncodedCallbackFields for Model {
    fn data_active(&mut self) -> bool {
        self.push(Op::DataActive);
        self.active
    }
    fn set_track_index(&mut self) {
        self.push(Op::SetTrackIndex);
        self.track_set = true;
    }
    fn mark_delivered(&mut self) {
        self.push(Op::MarkDelivered);
        self.delivered = true;
    }
    fn profiler_begin(&mut self) -> u64 {
        assert!(!self.in_bracket, "profiler begun twice");
        self.push(Op::ProfilerBegin);
        self.in_bracket = true;
        self.start
    }
    fn encoded_packet(&mut self) {
        let op = Op::EncodedPacket {
            delivered: self.delivered,
            track_set: self.track_set,
            in_bracket: self.in_bracket,
        };
        self.push(op);
    }
    fn profiler_end(&mut self, start: u64) {
        assert!(self.in_bracket, "profiler ended without a begin");
        self.push(Op::ProfilerEnd(start));
        self.in_bracket = false;
    }
    fn is_video(&mut self) -> bool {
        self.push(Op::IsVideo);
        self.video
    }
    fn count_frame(&mut self) {
        self.push(Op::Count);
        self.total_frames += 1;
    }
    fn delay_active(&mut self) -> bool {
        self.push(Op::DelayActive);
        self.delay
    }
    fn release_packet(&mut self) {
        self.push(Op::Release);
        self.released = true;
    }
}

fn model(active: bool, video: bool, delay: bool, start: u64) -> Model {
    Model {
        active,
        video,
        delay,
        start,
        total_frames: 7,
        ..Model::default()
    }
}

/// The C, step by step.
fn expected(m: &Model) -> (Vec<Op>, u64) {
    let mut ops = vec![Op::DataActive];
    let mut total = m.total_frames;
    if m.active {
        ops.extend([
            Op::SetTrackIndex,
            Op::MarkDelivered,
            Op::ProfilerBegin,
            Op::EncodedPacket {
                delivered: true,
                track_set: true,
                in_bracket: true,
            },
            Op::ProfilerEnd(m.start),
            Op::IsVideo,
        ]);
        if m.video {
            ops.push(Op::Count);
            total += 1;
        }
    }
    ops.push(Op::DelayActive);
    if m.delay {
        ops.push(Op::Release);
    }
    (ops, total)
}

#[test]
fn inactive_output_makes_no_call_and_leaves_the_packet_alone() {
    let mut m = model(false, true, false, 55);
    encoded_callback(&mut m);
    assert_eq!(m.ops, [Op::DataActive, Op::DelayActive]);
    assert!(!m.track_set && !m.delivered);
    assert_eq!(m.total_frames, 7);
}

#[test]
fn active_video_packet_is_indexed_flagged_delivered_then_counted() {
    let mut m = model(true, true, false, 55);
    encoded_callback(&mut m);
    assert_eq!(
        m.ops,
        [
            Op::DataActive,
            Op::SetTrackIndex,
            Op::MarkDelivered,
            Op::ProfilerBegin,
            Op::EncodedPacket {
                delivered: true,
                track_set: true,
                in_bracket: true
            },
            Op::ProfilerEnd(55),
            Op::IsVideo,
            Op::Count,
            Op::DelayActive,
        ]
    );
    assert_eq!(m.total_frames, 8);
    assert!(!m.in_bracket && !m.released);
}

#[test]
fn active_audio_packet_is_delivered_but_not_counted() {
    let mut m = model(true, false, false, 3);
    encoded_callback(&mut m);
    assert!(m.ops.contains(&Op::ProfilerEnd(3)));
    assert!(!m.ops.contains(&Op::Count));
    assert_eq!(m.total_frames, 7);
}

#[test]
fn delayed_packet_is_released_after_delivery() {
    let mut m = model(true, true, true, 0);
    encoded_callback(&mut m);
    assert_eq!(m.ops.last(), Some(&Op::Release));
    assert_eq!(m.ops.get(m.ops.len() - 2), Some(&Op::DelayActive));
    assert_eq!(m.total_frames, 8);
}

#[test]
fn delayed_packet_is_released_when_capture_is_inactive() {
    let mut m = model(false, false, true, 0);
    encoded_callback(&mut m);
    assert_eq!(m.ops, [Op::DataActive, Op::DelayActive, Op::Release]);
}

#[test]
fn video_packets_accumulate_over_calls() {
    let mut m = model(true, true, false, 9);
    for _ in 0..3 {
        encoded_callback(&mut m);
        m.track_set = false;
        m.delivered = false;
    }
    assert_eq!(m.total_frames, 10);
    m.active = false;
    encoded_callback(&mut m);
    assert_eq!(m.total_frames, 10);
}

proptest! {
    #[test]
    fn matches_a_model_of_the_c(
        active in any::<bool>(),
        video in any::<bool>(),
        delay in any::<bool>(),
        start in prop_oneof![Just(0u64), any::<u64>()],
    ) {
        let mut m = model(active, video, delay, start);
        let (ops, total) = expected(&m);
        encoded_callback(&mut m);
        prop_assert_eq!(m.ops, ops);
        prop_assert_eq!(m.total_frames, total);
    }
}
