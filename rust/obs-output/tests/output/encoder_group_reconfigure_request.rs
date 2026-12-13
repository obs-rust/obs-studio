//! Tier 1 for `obs_output::encoder_group_reconfigure_request` (#6704): the
//! per-frame group reconfigure of a grouped video encoder on a model
//! encoder and group. An encoder without a group reads nothing else; a
//! grouped one reads and writes everything under the group mutex, in the
//! original's order. The decision is `encoder_group_reconfig::frame`: a new
//! request taken, the shared frame proposed, the apply on it (the
//! encoder's `reconfigure_requested` set), the last apply starting a held
//! request, a frame with nothing to do; two encoders of one group walked
//! in lockstep apply on the same pts.
use obs_output::encoder_group_reconfig::{
    self as reconfig, Encoder as EncoderReconfig, FrameInput, Group as GroupReconfig,
};
use obs_output::encoder_group_reconfigure_request::{
    GroupReconfigureRequest, handle_encoder_group_reconfigure_request as handle,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    LoadGroup,
    LockGroup,
    GetGroupReconfig,
    GetEncoderReconfig,
    GroupEncoders,
    GroupStarted,
    GroupLcm,
    CurPts,
    TimebaseNum,
    Divisor,
    RequestReconfigure,
    SetEncoderReconfig,
    SetGroupReconfig,
    UnlockGroup,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Group {
    reconfig: GroupReconfig,
    encoders: usize,
    started: u32,
    lcm: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Model {
    group: Option<Group>,
    loaded: bool,
    held: bool,
    encoder: EncoderReconfig,
    cur_pts: i64,
    timebase_num: u32,
    divisor: u32,
    reconfigure_requested: bool,
    calls: Vec<Call>,
}

impl Model {
    fn new(group: Option<Group>) -> Self {
        Self {
            group,
            loaded: false,
            held: false,
            encoder: EncoderReconfig::default(),
            cur_pts: 0,
            timebase_num: 1,
            divisor: 1,
            reconfigure_requested: false,
            calls: Vec::new(),
        }
    }

    fn held_group(&mut self) -> &mut Group {
        assert!(self.loaded && self.held, "group used unlocked");
        self.group.as_mut().expect("loaded group")
    }

    fn held_encoder(&self) {
        assert!(self.held, "encoder field used outside the group mutex");
    }

    fn run(&mut self) {
        self.calls.clear();
        handle(self);
        assert!(!self.held, "group left locked");
    }
}

impl GroupReconfigureRequest for Model {
    fn load_group(&mut self) -> bool {
        self.calls.push(Call::LoadGroup);
        self.loaded = self.group.is_some();
        self.loaded
    }
    fn lock_group(&mut self) {
        self.calls.push(Call::LockGroup);
        assert!(self.loaded && !self.held, "lock without a group or twice");
        self.held = true;
    }
    fn group_reconfig(&mut self) -> GroupReconfig {
        self.calls.push(Call::GetGroupReconfig);
        self.held_group().reconfig
    }
    fn encoder_reconfig(&mut self) -> EncoderReconfig {
        self.calls.push(Call::GetEncoderReconfig);
        self.held_encoder();
        self.encoder
    }
    fn group_encoders(&mut self) -> usize {
        self.calls.push(Call::GroupEncoders);
        self.held_group().encoders
    }
    fn group_started(&mut self) -> u32 {
        self.calls.push(Call::GroupStarted);
        self.held_group().started
    }
    fn group_divisors_lcm(&mut self) -> u32 {
        self.calls.push(Call::GroupLcm);
        self.held_group().lcm
    }
    fn cur_pts(&mut self) -> i64 {
        self.calls.push(Call::CurPts);
        self.held_encoder();
        self.cur_pts
    }
    fn timebase_num(&mut self) -> u32 {
        self.calls.push(Call::TimebaseNum);
        self.held_encoder();
        self.timebase_num
    }
    fn frame_rate_divisor(&mut self) -> u32 {
        self.calls.push(Call::Divisor);
        self.held_encoder();
        self.divisor
    }
    fn request_reconfigure(&mut self) {
        self.calls.push(Call::RequestReconfigure);
        self.held_encoder();
        self.reconfigure_requested = true;
    }
    fn set_encoder_reconfig(&mut self, reconfig: &EncoderReconfig) {
        self.calls.push(Call::SetEncoderReconfig);
        self.held_encoder();
        self.encoder = *reconfig;
    }
    fn set_group_reconfig(&mut self, reconfig: &GroupReconfig) {
        self.calls.push(Call::SetGroupReconfig);
        self.held_group().reconfig = *reconfig;
    }
    fn unlock_group(&mut self) {
        self.calls.push(Call::UnlockGroup);
        assert!(self.held, "unlock without a lock");
        self.held = false;
    }
}

/// Every read under the lock, in the original's order (its argument reads
/// are unordered in C; this is the order the list names them).
const READS: [Call; 10] = [
    Call::LoadGroup,
    Call::LockGroup,
    Call::GetGroupReconfig,
    Call::GetEncoderReconfig,
    Call::GroupEncoders,
    Call::GroupStarted,
    Call::GroupLcm,
    Call::CurPts,
    Call::TimebaseNum,
    Call::Divisor,
];

const WRITES: [Call; 3] = [
    Call::SetEncoderReconfig,
    Call::SetGroupReconfig,
    Call::UnlockGroup,
];

fn calls(apply: bool) -> Vec<Call> {
    let mut calls = READS.to_vec();
    if apply {
        calls.push(Call::RequestReconfigure);
    }
    calls.extend(WRITES);
    calls
}

fn group(reconfig: GroupReconfig, encoders: usize, started: u32, lcm: u32) -> Group {
    Group {
        reconfig,
        encoders,
        started,
        lcm,
    }
}

#[test]
fn encoder_without_group_reads_nothing_else() {
    let mut model = Model::new(None);
    model.cur_pts = 7;
    model.encoder.last_reconfigure_request = 3;
    let before = model.clone();
    model.run();
    assert_eq!(model.calls, [Call::LoadGroup]);
    assert!(!model.reconfigure_requested);
    assert_eq!(model.encoder, before.encoder);
}

#[test]
fn new_request_is_taken_and_the_shared_frame_proposed() {
    // Request 1 started by an update; this encoder took none yet.
    let reconfig = GroupReconfig {
        reconfigure_request: 1,
        ..GroupReconfig::default()
    };
    let mut model = Model::new(Some(group(reconfig, 2, 2, 2)));
    model.cur_pts = 3_003;
    model.timebase_num = 1_001;
    model.divisor = 1;
    model.run();
    assert_eq!(model.calls, calls(false));
    assert!(!model.reconfigure_requested);
    assert_eq!(model.encoder.last_reconfigure_request, 1);
    assert_eq!(model.encoder.last_handled_reconfigure_request, 0);
    let group = model.group.expect("group");
    // 3003 + 1001 rounded up to a multiple of 1001 * 2.
    assert_eq!(group.reconfig.next_pts, 4_004);
    assert_eq!(group.reconfig.encoders_updated_next_pts, 1);
    assert_eq!(group.reconfig.encoders_reconfigured, 0);
}

#[test]
fn shared_frame_applies_the_settings() {
    let reconfig = GroupReconfig {
        reconfigure_request: 4,
        next_pts: 10,
        encoders_updated_next_pts: 2,
        encoders_reconfigured: 0,
        reconfigure_again: false,
    };
    let mut model = Model::new(Some(group(reconfig, 2, 2, 1)));
    model.cur_pts = 10;
    model.encoder = EncoderReconfig {
        last_reconfigure_request: 4,
        last_handled_reconfigure_request: 3,
    };
    model.run();
    assert_eq!(model.calls, calls(true));
    assert!(model.reconfigure_requested);
    assert_eq!(model.encoder.last_handled_reconfigure_request, 4);
    let group = model.group.expect("group");
    assert_eq!(group.reconfig.encoders_reconfigured, 1);
    assert_eq!(group.reconfig.reconfigure_request, 4);
}

#[test]
fn last_apply_starts_the_held_request() {
    let reconfig = GroupReconfig {
        reconfigure_request: 4,
        next_pts: 10,
        encoders_updated_next_pts: 2,
        encoders_reconfigured: 1,
        reconfigure_again: true,
    };
    let mut model = Model::new(Some(group(reconfig, 2, 2, 1)));
    model.cur_pts = 10;
    model.encoder = EncoderReconfig {
        last_reconfigure_request: 4,
        last_handled_reconfigure_request: 3,
    };
    model.run();
    assert_eq!(model.calls, calls(true));
    assert!(model.reconfigure_requested);
    let group = model.group.expect("group");
    assert_eq!(group.reconfig.reconfigure_request, 5);
    assert_eq!(group.reconfig.encoders_updated_next_pts, 0);
    assert_eq!(group.reconfig.encoders_reconfigured, 0);
    assert!(!group.reconfig.reconfigure_again);
}

#[test]
fn frame_with_nothing_to_do_writes_the_same_back() {
    let reconfig = GroupReconfig {
        reconfigure_request: 4,
        next_pts: 10,
        encoders_updated_next_pts: 2,
        encoders_reconfigured: 2,
        reconfigure_again: false,
    };
    let mut model = Model::new(Some(group(reconfig, 2, 2, 1)));
    model.cur_pts = 12;
    model.encoder = EncoderReconfig {
        last_reconfigure_request: 4,
        last_handled_reconfigure_request: 4,
    };
    let before = model.clone();
    model.run();
    assert_eq!(model.calls, calls(false));
    assert!(!model.reconfigure_requested);
    assert_eq!(model.encoder, before.encoder);
    assert_eq!(model.group, before.group);
}

/// Two encoders of one group, the group's fields shared between them as
/// the real group's are, at divisors 1 and 2 (LCM 2). After an update both
/// apply exactly once, on the same pts, which is a multiple of the LCM.
#[test]
fn two_encoders_apply_on_the_same_pts() {
    let mut shared = group(GroupReconfig::default(), 2, 2, 2);
    reconfig::new_request(&mut shared.reconfig);
    let mut encoders = [Model::new(None), Model::new(None)];
    encoders[1].divisor = 2;
    let mut applied: [Vec<i64>; 2] = [Vec::new(), Vec::new()];

    for _ in 0..8 {
        for (index, model) in encoders.iter_mut().enumerate() {
            model.group = Some(shared);
            model.reconfigure_requested = false;
            model.run();
            shared = model.group.expect("group");
            if model.reconfigure_requested {
                applied[index].push(model.cur_pts);
            }
            model.cur_pts += i64::from(model.timebase_num * model.divisor);
        }
    }
    assert_eq!(applied[0].len(), 1, "{applied:?}");
    assert_eq!(applied[0], applied[1]);
    assert_eq!(applied[0][0] % 2, 0);
    assert_eq!(shared.reconfig.encoders_reconfigured, 2);
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    })]
    /// The glue copies every field in and out unchanged: the result is the
    /// decision's on the same values.
    #[test]
    fn result_is_the_decision_on_the_copied_fields(
        request in 0u64..4,
        next_pts in -2i64..12,
        updated in 0u32..4,
        reconfigured in 0u32..4,
        again in any::<bool>(),
        encoders in 0usize..4,
        started in 0u32..4,
        lcm in 0u32..4,
        last in 0u64..4,
        last_handled in 0u64..4,
        cur_pts in -2i64..12,
        timebase_num in 0u32..3,
        divisor in 0u32..3,
    ) {
        let reconfig = GroupReconfig {
            reconfigure_request: request,
            next_pts,
            encoders_updated_next_pts: updated,
            encoders_reconfigured: reconfigured,
            reconfigure_again: again,
        };
        let mut model = Model::new(Some(group(reconfig, encoders, started, lcm)));
        model.encoder = EncoderReconfig {
            last_reconfigure_request: last,
            last_handled_reconfigure_request: last_handled,
        };
        model.cur_pts = cur_pts;
        model.timebase_num = timebase_num;
        model.divisor = divisor;
        model.run();

        let mut want_group = reconfig;
        let mut want_encoder = EncoderReconfig {
            last_reconfigure_request: last,
            last_handled_reconfigure_request: last_handled,
        };
        let apply = reconfig::frame(&mut want_group, &mut want_encoder, &FrameInput {
            num_encoders: encoders,
            num_encoders_started: started,
            frame_rate_divisors_lcm: lcm,
            cur_pts,
            timebase_num,
            frame_rate_divisor: divisor,
        });
        prop_assert_eq!(model.calls, calls(apply));
        prop_assert_eq!(model.reconfigure_requested, apply);
        prop_assert_eq!(model.encoder, want_encoder);
        prop_assert_eq!(model.group.expect("group").reconfig, want_group);
        prop_assert_eq!(model.cur_pts, cur_pts);
    }
}
