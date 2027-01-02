//! Tier 1 for `obs_output::gpu_encode_accept` (#7706) on a model encoder: which gate
//! refuses a frame and what ran before it, the divisor over several frames, the settings
//! update and the first frame's start time. Tier 3 compares every combination with the
//! original C.
use obs_output::encoder_packet_ts::Timebase;
use obs_output::gpu_encode_accept::{GpuEncodeAccept, Paired, accept};

const NOW: u64 = 1_000;

/// The calls that other code can see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Group,
    Get(usize),
    Release,
    Pause(u64),
    Counter(u32),
    Reconfigure,
    Clear,
    Update,
    Start(u64),
    StartSet,
}
use Call::{Clear, Counter, Get, Group, Pause, Reconfigure, Release, Start, StartSet, Update};

/// A paired encoder: gone, or alive with the first raw timestamp it announced.
type Pair = Option<Option<u64>>;

#[derive(Debug, Default)]
struct Model {
    failed: bool,
    group_start: Option<u64>,
    start_ts: u64,
    first_received: bool,
    paired: Vec<Pair>,
    held: Option<usize>,
    paused: bool,
    counter: u32,
    divisor: u32,
    requested: bool,
    /// The group reconfigure asks for an update.
    group_requests: bool,
    calls: Vec<Call>,
}

impl Model {
    fn new() -> Self {
        Self {
            divisor: 1,
            ..Self::default()
        }
    }

    /// Whether it takes a frame, and the calls.
    fn run(&mut self, timestamp: u64) -> (Option<Timebase>, Vec<Call>) {
        let taken = accept(self, timestamp);
        assert_eq!(self.held, None, "a paired reference left held");
        (taken, std::mem::take(&mut self.calls))
    }

    fn calls(mut self) -> Vec<Call> {
        let (taken, calls) = self.run(NOW);
        assert_eq!(taken, None, "the frame was taken");
        calls
    }
}

impl GpuEncodeAccept for Model {
    fn failed(&mut self) -> bool {
        self.failed
    }
    fn has_group(&mut self) -> bool {
        self.group_start.is_some()
    }
    fn start_ts(&mut self) -> u64 {
        self.start_ts
    }
    fn group_start_timestamp(&mut self) -> u64 {
        self.calls.push(Group);
        self.group_start.expect("a group")
    }
    fn first_received(&mut self) -> bool {
        self.first_received
    }
    fn paired_count(&mut self) -> usize {
        self.paired.len()
    }
    fn paired_get(&mut self, index: usize) -> Paired {
        self.calls.push(Get(index));
        assert_eq!(self.held, None, "two paired references held");
        if self.paired[index].is_none() {
            return Paired::Gone;
        }
        self.held = Some(index);
        Paired::Alive
    }
    fn paired_first_raw_ts(&mut self) -> Option<u64> {
        self.paired[self.held.expect("a held paired encoder")].expect("alive")
    }
    fn paired_release(&mut self) {
        self.calls.push(Release);
        assert!(self.held.take().is_some(), "nothing held");
    }
    fn pause_check(&mut self, timestamp: u64) -> bool {
        self.calls.push(Pause(timestamp));
        self.paused
    }
    fn counter(&mut self) -> u32 {
        self.counter
    }
    fn set_counter(&mut self, counter: u32) {
        self.calls.push(Counter(counter));
        self.counter = counter;
    }
    fn frame_rate_divisor(&mut self) -> u32 {
        self.divisor
    }
    fn group_reconfigure(&mut self) {
        self.calls.push(Reconfigure);
        self.requested |= self.group_requests;
    }
    fn reconfigure_requested(&mut self) -> bool {
        self.requested
    }
    fn clear_reconfigure_requested(&mut self) {
        self.calls.push(Clear);
        self.requested = false;
    }
    fn update(&mut self) {
        self.calls.push(Update);
    }
    fn set_start_ts(&mut self, start_ts: u64) {
        self.calls.push(Start(start_ts));
        self.start_ts = start_ts;
    }
    fn mark_start_ts_set(&mut self) {
        self.calls.push(StartSet);
    }
    fn timebase_num(&mut self) -> u32 {
        1001
    }
    fn timebase_den(&mut self) -> u32 {
        60_000
    }
}

#[test]
fn a_failed_encoder_takes_no_frame() {
    let mut model = Model::new();
    model.failed = true;
    model.group_start = Some(NOW);
    assert_eq!(model.calls(), []);
}

#[test]
fn a_grouped_encoder_waits_for_the_start_of_its_group() {
    let mut model = Model::new();
    model.group_start = Some(NOW + 1);
    let (taken, calls) = model.run(NOW);
    assert_eq!((taken, calls), (None, vec![Group]));
    assert!(model.run(NOW + 1).0.is_some());
    // Once started, it does not ask its group again.
    assert!(!model.run(NOW).1.contains(&Group));
}

#[test]
fn the_first_frame_waits_for_the_paired_encoders() {
    let waits = |paired: Vec<Pair>| {
        let mut model = Model::new();
        model.paired = paired;
        model.calls()
    };
    // Not received, and late; the walk stops there.
    assert_eq!(waits(vec![Some(None), Some(None)]), [Get(0), Release]);
    assert_eq!(
        waits(vec![None, Some(Some(NOW + 1)), Some(None)]),
        [Get(0), Get(1), Release]
    );
}

#[test]
fn an_encoder_that_received_a_frame_does_not_wait() {
    let mut model = Model::new();
    model.paired = vec![Some(None)];
    model.first_received = true;
    assert!(model.run(NOW).0.is_some());
}

#[test]
fn a_paused_encoder_does_not_count_the_frame() {
    let mut model = Model::new();
    model.paused = true;
    assert_eq!(model.calls(), [Pause(NOW)]);
}

#[test]
fn a_divisor_takes_every_nth_frame() {
    let mut model = Model::new();
    model.divisor = 3;
    let taken: Vec<bool> = (0..7)
        .map(|frame| model.run(NOW + frame).0.is_some())
        .collect();
    assert_eq!(taken, [true, false, false, true, false, false, true]);
    assert_eq!(model.start_ts, NOW);
    // A skipped frame only steps the counter.
    assert_eq!(model.run(NOW), (None, vec![Pause(NOW), Counter(2)]));
}

#[test]
fn an_update_that_the_group_asks_for_runs_on_the_same_frame() {
    let mut model = Model::new();
    model.group_requests = true;
    let (taken, calls) = model.run(NOW);
    assert_eq!(
        calls,
        [
            Pause(NOW),
            Counter(0),
            Reconfigure,
            Clear,
            Update,
            Start(NOW),
            StartSet
        ]
    );
    let timebase = taken.expect("taken");
    assert_eq!((timebase.num, timebase.den), (1001, 60_000));
}

#[test]
fn the_timebase_of_the_packet_includes_the_divisor() {
    let mut model = Model::new();
    model.divisor = 2;
    assert_eq!(model.run(NOW).0.expect("taken").num, 2002);
}
