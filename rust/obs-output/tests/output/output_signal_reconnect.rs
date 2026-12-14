//! Tier 1 (#6797): `signal_reconnect()` on a recording model of its steps.
//! The delay is read once, then "reconnect" is sent once with the delay in
//! whole seconds, rounded down (0, 999, 1000, 1999 and `UINT32_MAX` ms). A
//! proptest runs any delay against a model of the C's `uint32_t` division.
use obs_output::output_signal_reconnect::{SignalReconnectFields, signal_reconnect, timeout_sec};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    RetryCurMsec,
    Send(i64),
}

#[derive(Clone, Debug, Default)]
struct Model {
    msec: u32,
    ops: Vec<Op>,
}

impl SignalReconnectFields for Model {
    fn retry_cur_msec(&mut self) -> u32 {
        self.ops.push(Op::RetryCurMsec);
        self.msec
    }
    fn send(&mut self, timeout_sec: i64) {
        self.ops.push(Op::Send(timeout_sec));
    }
}

fn ops(msec: u32) -> Vec<Op> {
    let mut output = Model {
        msec,
        ops: Vec::new(),
    };
    signal_reconnect(&mut output);
    output.ops
}

#[test]
fn the_timeout_is_the_delay_in_whole_seconds() {
    assert_eq!(timeout_sec(0), 0);
    assert_eq!(timeout_sec(1), 0);
    assert_eq!(timeout_sec(999), 0);
    assert_eq!(timeout_sec(1000), 1);
    assert_eq!(timeout_sec(1999), 1);
    assert_eq!(timeout_sec(2000), 2);
    assert_eq!(timeout_sec(u32::MAX), 4_294_967);
}

#[test]
fn the_delay_is_read_once_then_sent_once() {
    assert_eq!(ops(0), [Op::RetryCurMsec, Op::Send(0)]);
    assert_eq!(ops(999), [Op::RetryCurMsec, Op::Send(0)]);
    assert_eq!(ops(1000), [Op::RetryCurMsec, Op::Send(1)]);
    assert_eq!(ops(10_000), [Op::RetryCurMsec, Op::Send(10)]);
    assert_eq!(ops(u32::MAX), [Op::RetryCurMsec, Op::Send(4_294_967)]);
}

#[test]
fn the_timeout_is_never_negative() {
    // The C divides the uint32_t before widening, so no delay wraps.
    assert_eq!(ops(0x8000_0000), [Op::RetryCurMsec, Op::Send(2_147_483)]);
}

proptest! {
    #[test]
    fn signal_reconnect_matches_a_model_of_the_c(msec in any::<u32>()) {
        let expected = i64::from(msec / 1000);
        prop_assert_eq!(timeout_sec(msec), expected);
        prop_assert_eq!(ops(msec), vec![Op::RetryCurMsec, Op::Send(expected)]);
    }
}
