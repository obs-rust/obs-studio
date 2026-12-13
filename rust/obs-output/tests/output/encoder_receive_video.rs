//! Tier 1 for `obs_output::encoder_receive_video` (#6693): one video frame
//! of a non-texture encoder on a model. The group start wait under the
//! group mutex, the paired walk (a gone encoder skipped, one not received
//! or late holding the frame back, each held reference released, the count
//! read before each one), the pause drop, the group reconfigure, the frame
//! planes, the first frame's start time, the pts and its step after a
//! successful encode, all inside the profiler scope, with the exact order
//! of every read, write and call.
use obs_output::encoder_receive_video::{Paired, ReceiveVideo, receive_video};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    ProfileStart,
    Timestamp,
    HasGroup,
    StartTs,
    GroupLock,
    GroupStart,
    GroupUnlock,
    FirstReceived,
    PairedCount,
    PairedGet(usize),
    PairedFirstReceived,
    PairedFirstRawTs,
    PairedRelease,
    PauseCheck(u64),
    GroupReconfigure,
    FramePlanes,
    SetStartTs(u64),
    MarkStartTsSet,
    CurPts,
    FramePts(i64),
    Encode,
    TimebaseNum,
    Divisor,
    SetCurPts(i64),
    ProfileEnd,
}

/// A paired encoder of the model: gone, or alive with its state.
#[derive(Clone, Copy, Debug)]
struct Pair {
    alive: bool,
    first_received: bool,
    first_raw_ts: u64,
}

const READY: Pair = Pair {
    alive: true,
    first_received: true,
    first_raw_ts: 1_000,
};

#[derive(Debug)]
struct Model {
    timestamp: u64,
    group: bool,
    group_start: u64,
    start_ts: u64,
    first_received: bool,
    paired: Vec<Pair>,
    held: Option<usize>,
    pause: bool,
    cur_pts: i64,
    encode: bool,
    timebase_num: u32,
    divisor: u32,
    calls: Vec<Call>,
}

impl Model {
    fn new() -> Self {
        Self {
            timestamp: 1_000,
            group: false,
            group_start: 0,
            start_ts: 0,
            first_received: false,
            paired: Vec::new(),
            held: None,
            pause: false,
            cur_pts: 0,
            encode: true,
            timebase_num: 1,
            divisor: 1,
            calls: Vec::new(),
        }
    }

    fn run(mut self) -> Self {
        receive_video(&mut self);
        assert!(self.held.is_none(), "a paired reference left held");
        self
    }

    fn held(&self) -> Pair {
        self.paired[self.held.expect("a held paired encoder")]
    }
}

impl ReceiveVideo for Model {
    fn profile_start(&mut self) {
        self.calls.push(Call::ProfileStart);
    }
    fn timestamp(&mut self) -> u64 {
        self.calls.push(Call::Timestamp);
        self.timestamp
    }
    fn has_group(&mut self) -> bool {
        self.calls.push(Call::HasGroup);
        self.group
    }
    fn start_ts(&mut self) -> u64 {
        self.calls.push(Call::StartTs);
        self.start_ts
    }
    fn group_lock(&mut self) {
        self.calls.push(Call::GroupLock);
    }
    fn group_start_timestamp(&mut self) -> u64 {
        self.calls.push(Call::GroupStart);
        self.group_start
    }
    fn group_unlock(&mut self) {
        self.calls.push(Call::GroupUnlock);
    }
    fn first_received(&mut self) -> bool {
        self.calls.push(Call::FirstReceived);
        self.first_received
    }
    fn paired_count(&mut self) -> usize {
        self.calls.push(Call::PairedCount);
        self.paired.len()
    }
    fn paired_get(&mut self, index: usize) -> Paired {
        self.calls.push(Call::PairedGet(index));
        assert!(self.held.is_none(), "two paired references held");
        if self.paired[index].alive {
            self.held = Some(index);
            Paired::Alive
        } else {
            Paired::Gone
        }
    }
    fn paired_first_received(&mut self) -> bool {
        self.calls.push(Call::PairedFirstReceived);
        self.held().first_received
    }
    fn paired_first_raw_ts(&mut self) -> u64 {
        self.calls.push(Call::PairedFirstRawTs);
        self.held().first_raw_ts
    }
    fn paired_release(&mut self) {
        self.calls.push(Call::PairedRelease);
        assert!(self.held.take().is_some(), "release without a reference");
    }
    fn pause_check(&mut self, timestamp: u64) -> bool {
        self.calls.push(Call::PauseCheck(timestamp));
        self.pause
    }
    fn group_reconfigure(&mut self) {
        self.calls.push(Call::GroupReconfigure);
    }
    fn frame_planes(&mut self) {
        self.calls.push(Call::FramePlanes);
    }
    fn set_start_ts(&mut self, start_ts: u64) {
        self.calls.push(Call::SetStartTs(start_ts));
        self.start_ts = start_ts;
    }
    fn mark_start_ts_set(&mut self) {
        self.calls.push(Call::MarkStartTsSet);
    }
    fn cur_pts(&mut self) -> i64 {
        self.calls.push(Call::CurPts);
        self.cur_pts
    }
    fn frame_pts(&mut self, pts: i64) {
        self.calls.push(Call::FramePts(pts));
    }
    fn encode(&mut self) -> bool {
        self.calls.push(Call::Encode);
        self.encode
    }
    fn timebase_num(&mut self) -> u32 {
        self.calls.push(Call::TimebaseNum);
        self.timebase_num
    }
    fn frame_rate_divisor(&mut self) -> u32 {
        self.calls.push(Call::Divisor);
        self.divisor
    }
    fn set_cur_pts(&mut self, pts: i64) {
        self.calls.push(Call::SetCurPts(pts));
        self.cur_pts = pts;
    }
    fn profile_end(&mut self) {
        self.calls.push(Call::ProfileEnd);
    }
}

/// The calls after the paired walk of a frame that is encoded, from the
/// pause check on.
fn encoded_tail(timestamp: u64, first: bool, pts: i64, next: Option<i64>) -> Vec<Call> {
    let mut calls = vec![
        Call::Timestamp,
        Call::PauseCheck(timestamp),
        Call::GroupReconfigure,
        Call::FramePlanes,
        Call::StartTs,
    ];
    if first {
        calls.extend([
            Call::Timestamp,
            Call::SetStartTs(timestamp),
            Call::MarkStartTsSet,
        ]);
    }
    calls.extend([Call::CurPts, Call::FramePts(pts), Call::Encode]);
    if let Some(next) = next {
        calls.extend([
            Call::CurPts,
            Call::TimebaseNum,
            Call::Divisor,
            Call::SetCurPts(next),
        ]);
    }
    calls.push(Call::ProfileEnd);
    calls
}

#[test]
fn first_frame_of_a_lone_encoder_starts_and_steps() {
    let model = Model::new().run();
    let mut want = vec![
        Call::ProfileStart,
        Call::HasGroup,
        Call::FirstReceived,
        Call::PairedCount,
    ];
    want.extend(encoded_tail(1_000, true, 0, Some(1)));
    assert_eq!(model.calls, want);
    assert_eq!(model.start_ts, 1_000);
    assert_eq!(model.cur_pts, 1);
}

#[test]
fn later_frame_keeps_start_ts_and_steps_by_the_divisor() {
    let mut model = Model::new();
    model.start_ts = 500;
    model.first_received = true;
    model.cur_pts = 10;
    model.timebase_num = 1001;
    model.divisor = 2;
    let model = model.run();
    let mut want = vec![Call::ProfileStart, Call::HasGroup, Call::FirstReceived];
    want.extend(encoded_tail(1_000, false, 10, Some(10 + 2002)));
    assert_eq!(model.calls, want);
    assert_eq!(model.start_ts, 500);
    assert_eq!(model.cur_pts, 2012);
}

#[test]
fn failed_encode_leaves_cur_pts() {
    let mut model = Model::new();
    model.first_received = true;
    model.cur_pts = 7;
    model.encode = false;
    let model = model.run();
    let mut want = vec![Call::ProfileStart, Call::HasGroup, Call::FirstReceived];
    want.extend(encoded_tail(1_000, true, 7, None));
    assert_eq!(model.calls, want);
    assert_eq!(model.cur_pts, 7);
    // The start time is still taken: the frame got as far as the encode.
    assert_eq!(model.start_ts, 1_000);
}

#[test]
fn cur_pts_step_wraps_as_c() {
    let mut model = Model::new();
    model.first_received = true;
    model.cur_pts = i64::MAX;
    model.timebase_num = u32::MAX;
    model.divisor = u32::MAX;
    let model = model.run();
    let step = i64::from(u32::MAX.wrapping_mul(u32::MAX));
    assert_eq!(model.cur_pts, i64::MAX.wrapping_add(step));
}

#[test]
fn paused_frame_is_dropped_before_the_reconfigure() {
    let mut model = Model::new();
    model.first_received = true;
    model.pause = true;
    let model = model.run();
    assert_eq!(
        model.calls,
        [
            Call::ProfileStart,
            Call::HasGroup,
            Call::FirstReceived,
            Call::Timestamp,
            Call::PauseCheck(1_000),
            Call::ProfileEnd,
        ]
    );
    assert_eq!(model.start_ts, 0);
}

/// The group starts on one frame: an earlier or a later one waits.
#[test]
fn grouped_encoder_waits_for_the_group_start_under_the_lock() {
    for group_start in [0, 999, 1_001, 2_000] {
        let mut model = Model::new();
        model.group = true;
        model.group_start = group_start;
        let model = model.run();
        assert_eq!(
            model.calls,
            [
                Call::ProfileStart,
                Call::HasGroup,
                Call::StartTs,
                Call::GroupLock,
                Call::GroupStart,
                Call::Timestamp,
                Call::GroupUnlock,
                Call::ProfileEnd,
            ],
            "group start {group_start}"
        );
    }
}

#[test]
fn grouped_encoder_on_the_group_start_frame_goes_on() {
    let mut model = Model::new();
    model.group = true;
    model.group_start = 1_000;
    let model = model.run();
    let mut want = vec![
        Call::ProfileStart,
        Call::HasGroup,
        Call::StartTs,
        Call::GroupLock,
        Call::GroupStart,
        Call::Timestamp,
        Call::GroupUnlock,
        Call::FirstReceived,
        Call::PairedCount,
    ];
    want.extend(encoded_tail(1_000, true, 0, Some(1)));
    assert_eq!(model.calls, want);
}

#[test]
fn started_grouped_encoder_skips_the_group_wait() {
    let mut model = Model::new();
    model.group = true;
    model.group_start = u64::MAX;
    model.start_ts = 1;
    model.first_received = true;
    let model = model.run();
    let mut want = vec![
        Call::ProfileStart,
        Call::HasGroup,
        Call::StartTs,
        Call::FirstReceived,
    ];
    want.extend(encoded_tail(1_000, false, 0, Some(1)));
    assert_eq!(model.calls, want);
}

#[test]
fn ready_paired_encoders_let_the_first_frame_through() {
    let mut model = Model::new();
    model.paired = vec![
        READY,
        Pair {
            alive: false,
            ..READY
        },
        READY,
    ];
    let model = model.run();
    let mut want = vec![Call::ProfileStart, Call::HasGroup, Call::FirstReceived];
    want.push(Call::PairedCount);
    for (index, alive) in [(0, true), (1, false), (2, true)] {
        want.push(Call::PairedCount);
        want.push(Call::PairedGet(index));
        if alive {
            want.extend([
                Call::PairedFirstReceived,
                Call::PairedFirstRawTs,
                Call::Timestamp,
                Call::PairedRelease,
            ]);
        }
    }
    want.push(Call::PairedCount);
    want.extend(encoded_tail(1_000, true, 0, Some(1)));
    assert_eq!(model.calls, want);
}

#[test]
fn paired_encoder_without_its_first_frame_holds_it_back() {
    let mut model = Model::new();
    model.paired = vec![
        READY,
        Pair {
            first_received: false,
            ..READY
        },
        READY,
    ];
    let model = model.run();
    assert_eq!(
        model.calls,
        [
            Call::ProfileStart,
            Call::HasGroup,
            Call::FirstReceived,
            Call::PairedCount,
            Call::PairedCount,
            Call::PairedGet(0),
            Call::PairedFirstReceived,
            Call::PairedFirstRawTs,
            Call::Timestamp,
            Call::PairedRelease,
            Call::PairedCount,
            Call::PairedGet(1),
            Call::PairedFirstReceived,
            Call::PairedRelease,
            Call::ProfileEnd,
        ]
    );
}

#[test]
fn late_paired_encoder_holds_the_first_frame_back() {
    let mut model = Model::new();
    let first_raw_ts = 5_000;
    assert!(obs_output::encoder_audio_start::paired_late(
        first_raw_ts,
        model.timestamp
    ));
    model.paired = vec![Pair {
        first_raw_ts,
        ..READY
    }];
    let model = model.run();
    assert_eq!(
        model.calls,
        [
            Call::ProfileStart,
            Call::HasGroup,
            Call::FirstReceived,
            Call::PairedCount,
            Call::PairedCount,
            Call::PairedGet(0),
            Call::PairedFirstReceived,
            Call::PairedFirstRawTs,
            Call::Timestamp,
            Call::PairedRelease,
            Call::ProfileEnd,
        ]
    );
}

#[test]
fn received_encoder_skips_the_paired_walk() {
    let mut model = Model::new();
    model.first_received = true;
    model.paired = vec![Pair {
        first_received: false,
        ..READY
    }];
    let model = model.run();
    let mut want = vec![Call::ProfileStart, Call::HasGroup, Call::FirstReceived];
    want.extend(encoded_tail(1_000, true, 0, Some(1)));
    assert_eq!(model.calls, want);
}
