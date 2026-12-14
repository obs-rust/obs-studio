//! Tier 1 (#6792): `raw_audio_monitoring_callback()` on a recording model of
//! its steps. A NULL packet stops before anything else is asked; an empty
//! one stops after its frame count, before `data_active()`; an inactive one
//! stops after the active check; an active packet with frames reaches the
//! plugin once. A proptest runs any packet and active answer over a model
//! of the C.
use obs_output::output_raw_audio_monitoring_callback::{
    RawAudioMonitoringCallbackFields, raw_audio_monitoring_callback,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    HasPacket,
    Frames,
    DataActive,
    Deliver,
}

#[derive(Clone, Debug, Default)]
struct Model {
    packet: Option<u32>,
    active: bool,
    ops: Vec<Op>,
}

impl RawAudioMonitoringCallbackFields for Model {
    fn has_packet(&mut self) -> bool {
        self.ops.push(Op::HasPacket);
        self.packet.is_some()
    }
    fn frames(&mut self) -> u32 {
        self.ops.push(Op::Frames);
        self.packet.expect("frames read for a NULL packet")
    }
    fn data_active(&mut self) -> bool {
        self.ops.push(Op::DataActive);
        self.active
    }
    fn raw_audio_monitoring(&mut self) {
        assert!(self.packet.is_some(), "NULL packet delivered");
        self.ops.push(Op::Deliver);
    }
}

fn model(packet: Option<u32>, active: bool) -> Model {
    Model {
        packet,
        active,
        ops: Vec::new(),
    }
}

/// The C, step by step.
fn expected(packet: Option<u32>, active: bool) -> Vec<Op> {
    let mut ops = vec![Op::HasPacket];
    let Some(frames) = packet else {
        return ops;
    };
    ops.push(Op::Frames);
    if frames == 0 {
        return ops;
    }
    ops.push(Op::DataActive);
    if active {
        ops.push(Op::Deliver);
    }
    ops
}

#[test]
fn null_packet_stops_before_anything_is_asked() {
    for active in [false, true] {
        let mut m = model(None, active);
        raw_audio_monitoring_callback(&mut m);
        assert_eq!(m.ops, [Op::HasPacket]);
    }
}

#[test]
fn empty_packet_stops_before_the_active_check() {
    for active in [false, true] {
        let mut m = model(Some(0), active);
        raw_audio_monitoring_callback(&mut m);
        assert_eq!(m.ops, [Op::HasPacket, Op::Frames]);
    }
}

#[test]
fn inactive_packet_is_not_delivered() {
    let mut m = model(Some(1024), false);
    raw_audio_monitoring_callback(&mut m);
    assert_eq!(m.ops, [Op::HasPacket, Op::Frames, Op::DataActive]);
}

#[test]
fn active_packet_is_delivered_once() {
    for frames in [1, 1024, u32::MAX] {
        let mut m = model(Some(frames), true);
        raw_audio_monitoring_callback(&mut m);
        assert_eq!(
            m.ops,
            [Op::HasPacket, Op::Frames, Op::DataActive, Op::Deliver]
        );
    }
}

proptest! {
    #[test]
    fn matches_a_model_of_the_c(
        packet in prop_oneof![Just(None), Just(Some(0u32)), any::<u32>().prop_map(Some)],
        active in any::<bool>(),
    ) {
        let mut m = model(packet, active);
        raw_audio_monitoring_callback(&mut m);
        prop_assert_eq!(m.ops, expected(packet, active));
    }
}
