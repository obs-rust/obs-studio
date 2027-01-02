//! Tier 1 for `obs_output::gpu_encode_job` (#7706) on a model job: the keyed-mutex
//! hand-off, the discarded input, the timing entry and who sends off the packet. Tier 3
//! compares every combination with the original C.
use obs_core::gpu_encode_dispatch::JobState;
use obs_output::gpu_encode_job::{Encoded, GpuEncodeJob, run_job, send_off};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Encode(i64, u64, u64),
    Wait,
    Advance(u64),
    Done,
    Time(i64, u64, u64, u64),
    Send(bool, bool),
}
use Call::{Advance, Done, Encode, Send, Time, Wait};

#[derive(Debug)]
struct Model {
    encoded: Encoded,
    synced: bool,
    timestamp: u64,
    pts: i64,
    divisor: u32,
    clock: u64,
    calls: Vec<Call>,
}

/// An encode that hands on `next_key`.
fn model(success: bool, next_key: u64) -> Model {
    Model {
        encoded: Encoded {
            success,
            received: success,
            next_key,
        },
        synced: false,
        timestamp: 500,
        pts: 10,
        divisor: 1,
        clock: 0,
        calls: Vec::new(),
    }
}

/// A job that locks key 4 and is expected to hand on 5.
fn job() -> JobState {
    JobState {
        lock_key: 4,
        expected_next_key: 5,
        ..JobState::default()
    }
}

impl GpuEncodeJob for Model {
    fn now(&mut self) -> u64 {
        self.clock += 1;
        self.clock
    }
    fn pts(&mut self) -> i64 {
        self.pts
    }
    fn set_pts(&mut self, pts: i64) {
        self.pts = pts;
    }
    fn timebase_num(&mut self) -> u32 {
        3
    }
    fn frame_rate_divisor(&mut self) -> u32 {
        self.divisor
    }
    fn timestamp(&mut self) -> u64 {
        self.timestamp
    }
    fn encode(&mut self, pts: i64, lock_key: u64, expected_next_key: u64) -> Encoded {
        self.calls.push(Encode(pts, lock_key, expected_next_key));
        self.encoded
    }
    fn synced(&mut self) -> bool {
        self.synced
    }
    fn wait_predecessor(&mut self) {
        self.calls.push(Wait);
    }
    fn advance_key(&mut self, lock_key: u64) {
        self.calls.push(Advance(lock_key));
    }
    fn done(&mut self) {
        self.calls.push(Done);
    }
    fn push_time(&mut self, pts: i64, cts: u64, fer: u64, ferc: u64) {
        self.calls.push(Time(pts, cts, fer, ferc));
    }
    fn send_packet(&mut self, success: bool, received: bool) {
        self.calls.push(Send(success, received));
    }
}

#[test]
fn a_lone_job_encodes_times_and_sends() {
    let (mut model, mut state) = (model(true, 5), job());
    model.divisor = 2;
    run_job(&mut model, &mut state);
    assert_eq!(
        model.calls,
        [Encode(10, 4, 5), Time(10, 500, 1, 2), Send(true, true)]
    );
    // One frame on, in units of the timebase: 3 * 2.
    assert_eq!(model.pts, 16);
    assert_eq!(state.actual_next_key, 5);
    assert!(state.success && state.received && state.send_off_done);
}

#[test]
fn a_discarded_input_gets_no_timing_entry() {
    // It succeeded, but handed on the key it locked.
    let mut discarded = model(true, 4);
    run_job(&mut discarded, &mut job());
    assert_eq!(discarded.calls, [Encode(10, 4, 5), Send(true, true)]);

    // An error with the same key gets one, without a complete time.
    let mut failed = model(false, 4);
    run_job(&mut failed, &mut job());
    assert_eq!(
        failed.calls,
        [Encode(10, 4, 5), Time(10, 500, 1, 0), Send(false, false)]
    );
}

#[test]
fn a_frame_without_a_timestamp_gets_no_timing_entry() {
    let mut model = model(true, 5);
    model.timestamp = 0;
    run_job(&mut model, &mut job());
    assert_eq!(model.calls, [Encode(10, 4, 5), Send(true, true)]);
}

#[test]
fn a_job_hands_on_the_key_that_its_encoder_kept() {
    let run = |next_key, has_successor, synced| {
        let (mut model, mut state) = (model(false, next_key), job());
        model.synced = synced;
        state.has_successor = has_successor;
        run_job(&mut model, &mut state);
        // Between the encode and the timing entry.
        (
            model.calls[1..model.calls.len() - 2].to_vec(),
            state.actual_next_key,
        )
    };
    assert_eq!(run(4, true, true), (vec![Wait, Advance(4), Done], 5));
    // Nobody waits for the last job, and a good key needs no help.
    assert_eq!(run(4, false, true), (vec![Done], 4));
    assert_eq!(run(5, true, true), (vec![Done], 5));
    // Without a sync the thread hands on what the encoder left.
    assert_eq!(run(4, true, false), (vec![], 4));
}

#[test]
fn a_shared_output_can_leave_the_packet_to_the_thread() {
    let sends = |success, shares_output, shares_non_interleaved_output| {
        let (mut model, mut state) = (model(success, 5), job());
        state.shares_output = shares_output;
        state.shares_non_interleaved_output = shares_non_interleaved_output;
        run_job(&mut model, &mut state);
        let sent = model.calls.contains(&Send(success, success));
        assert_eq!(state.send_off_done, sent);
        // The pts steps with the packet.
        assert_eq!(model.pts, if sent { 13 } else { 10 });
        sent
    };
    assert!(sends(true, false, false));
    assert!(sends(false, false, false));
    // An interleaved shared output takes a mutex, but not for an error.
    assert!(sends(true, true, false));
    assert!(!sends(false, true, false));
    // One without audio takes none.
    assert!(!sends(true, true, true));
    assert!(!sends(false, true, true));
}

#[test]
fn the_send_off_hands_on_the_state_and_steps_the_pts() {
    let (mut model, mut state) = (model(true, 5), job());
    state.success = true;
    send_off(&mut model, &state);
    assert_eq!(model.calls, [Send(true, false)]);
    assert_eq!(model.pts, 13);
}
