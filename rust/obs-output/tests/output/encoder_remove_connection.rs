//! Tier 1 for `obs_output::encoder_remove_connection` (#6296): the cases of
//! `test/cmocka/test_encoder_remove_connection.c` on a model encoder (an
//! audio encoder disconnected, shut down, uninitialized and inactive; two
//! grouped video encoders, where only the last stop resets the group), plus
//! the GPU and raw video routes, `shutdown` false, a wrapping count and the
//! order of every read and write.
use obs_output::encoder_bind::OBS_ENCODER_AUDIO;
use obs_output::encoder_group_reconfig::Group as Reconfig;
use obs_output::encoder_remove_connection::{Encoder, remove_connection};

const OBS_ENCODER_VIDEO: i32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Type,
    DisconnectAudio,
    GpuAvailable,
    StopGpu,
    StopRaw,
    LoadGroup,
    LockGroup,
    GroupStarted,
    SetGroupStarted(u32),
    ClearStartTimestamp,
    ResetLcm,
    GetReconfig,
    SetReconfig,
    UnlockGroup,
    Shutdown,
    ClearInitialized,
    SetInactive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Group {
    started: u32,
    start_timestamp: u64,
    lcm: u32,
    reconfig: Reconfig,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Model {
    encoder_type: i32,
    gpu: bool,
    group: Option<Group>,
    loaded: bool,
    group_held: bool,
    initialized: bool,
    active: bool,
    calls: Vec<Call>,
}

fn busy_reconfig() -> Reconfig {
    Reconfig {
        reconfigure_request: 7,
        next_pts: 1200,
        encoders_updated_next_pts: 2,
        encoders_reconfigured: 1,
        reconfigure_again: true,
    }
}

impl Model {
    fn new(encoder_type: i32) -> Self {
        Self {
            encoder_type,
            gpu: false,
            group: None,
            loaded: false,
            group_held: false,
            initialized: true,
            active: true,
            calls: Vec::new(),
        }
    }

    fn with_group(mut self, started: u32) -> Self {
        self.group = Some(Group {
            started,
            start_timestamp: 5_000,
            lcm: 6,
            reconfig: busy_reconfig(),
        });
        self
    }

    fn held_group(&mut self) -> &mut Group {
        assert!(self.loaded && self.group_held, "group used unlocked");
        self.group.as_mut().expect("loaded group")
    }

    fn connected_steps_done(&self) -> bool {
        self.calls
            .iter()
            .any(|c| matches!(c, DisconnectAudio | StopGpu | StopRaw))
    }
}

use Call::*;

impl Encoder for Model {
    fn encoder_type(&mut self) -> i32 {
        self.calls.push(Type);
        self.encoder_type
    }
    fn disconnect_audio(&mut self) {
        assert!(!self.group_held);
        self.calls.push(DisconnectAudio);
    }
    fn gpu_encode_available(&mut self) -> bool {
        self.calls.push(GpuAvailable);
        self.gpu
    }
    fn stop_gpu_encode(&mut self) {
        assert!(!self.group_held);
        self.calls.push(StopGpu);
    }
    fn stop_raw_video(&mut self) {
        assert!(!self.group_held);
        self.calls.push(StopRaw);
    }
    fn load_group(&mut self) -> bool {
        assert!(self.connected_steps_done(), "group read before disconnect");
        self.calls.push(LoadGroup);
        self.loaded = true;
        self.group.is_some()
    }
    fn lock_group(&mut self) {
        assert!(self.loaded && !self.group_held);
        self.calls.push(LockGroup);
        self.group_held = true;
    }
    fn group_started(&mut self) -> u32 {
        self.calls.push(GroupStarted);
        self.held_group().started
    }
    fn set_group_started(&mut self, started: u32) {
        self.calls.push(SetGroupStarted(started));
        self.held_group().started = started;
    }
    fn clear_start_timestamp(&mut self) {
        self.calls.push(ClearStartTimestamp);
        self.held_group().start_timestamp = 0;
    }
    fn reset_divisors_lcm(&mut self) {
        self.calls.push(ResetLcm);
        self.held_group().lcm = 1;
    }
    fn group_reconfig(&mut self) -> Reconfig {
        self.calls.push(GetReconfig);
        self.held_group().reconfig
    }
    fn set_group_reconfig(&mut self, reconfig: &Reconfig) {
        self.calls.push(SetReconfig);
        self.held_group().reconfig = *reconfig;
    }
    fn unlock_group(&mut self) {
        assert!(self.group_held);
        self.calls.push(UnlockGroup);
        self.group_held = false;
    }
    fn shutdown(&mut self) {
        assert!(!self.group_held, "shutdown under the group mutex");
        assert!(self.initialized, "shutdown after initialized cleared");
        self.calls.push(Shutdown);
    }
    fn clear_initialized(&mut self) {
        assert!(!self.group_held);
        self.calls.push(ClearInitialized);
        self.initialized = false;
    }
    fn set_inactive(&mut self) {
        assert!(!self.initialized, "inactive before uninitialized");
        self.calls.push(SetInactive);
        self.active = false;
    }
}

fn run(mut model: Model, shutdown: bool) -> Model {
    remove_connection(&mut model, shutdown);
    assert!(!model.group_held, "group mutex left held: {model:?}");
    assert!(!model.initialized && !model.active);
    model
}

/// test_audio_stop_disconnects_and_shuts_down: the audio mix is
/// disconnected, the encoder shut down, uninitialized and inactive; the GPU
/// test is not even asked.
#[test]
fn audio_encoder_disconnects_from_its_mix_and_shuts_down() {
    let model = run(Model::new(OBS_ENCODER_AUDIO), true);
    assert_eq!(
        model.calls,
        [
            Type,
            DisconnectAudio,
            LoadGroup,
            Shutdown,
            ClearInitialized,
            SetInactive
        ]
    );
}

/// full_stop()'s call: no shutdown.
#[test]
fn encode_error_route_skips_shutdown() {
    let model = run(Model::new(OBS_ENCODER_AUDIO), false);
    assert_eq!(
        model.calls,
        [
            Type,
            DisconnectAudio,
            LoadGroup,
            ClearInitialized,
            SetInactive
        ]
    );
}

#[test]
fn raw_video_encoder_stops_its_raw_video() {
    let model = run(Model::new(OBS_ENCODER_VIDEO), true);
    assert_eq!(
        model.calls,
        [
            Type,
            GpuAvailable,
            StopRaw,
            LoadGroup,
            Shutdown,
            ClearInitialized,
            SetInactive
        ]
    );
}

#[test]
fn texture_encoder_stops_its_gpu_encode() {
    let mut model = Model::new(OBS_ENCODER_VIDEO);
    model.gpu = true;
    let model = run(model, false);
    assert_eq!(
        model.calls,
        [
            Type,
            GpuAvailable,
            StopGpu,
            LoadGroup,
            ClearInitialized,
            SetInactive
        ]
    );
}

/// Any type that is not audio takes the video route, as the C's
/// `!= OBS_ENCODER_AUDIO`.
#[test]
fn unknown_type_takes_the_video_route() {
    let model = run(Model::new(42), false);
    assert_eq!(&model.calls[..3], [Type, GpuAvailable, StopRaw]);
}

/// test_group_reset_on_last_stop_only, first stop: the count goes to 1, the
/// start timestamp, LCM and reconfigure state are untouched.
#[test]
fn group_first_stop_only_counts_down() {
    let model = run(Model::new(OBS_ENCODER_VIDEO).with_group(2), true);
    assert_eq!(
        model.calls,
        [
            Type,
            GpuAvailable,
            StopRaw,
            LoadGroup,
            LockGroup,
            GroupStarted,
            SetGroupStarted(1),
            UnlockGroup,
            Shutdown,
            ClearInitialized,
            SetInactive
        ]
    );
    let group = model.group.unwrap();
    assert_eq!(group.started, 1);
    assert_eq!(group.start_timestamp, 5_000);
    assert_eq!(group.lcm, 6);
    assert_eq!(group.reconfig, busy_reconfig());
}

/// test_group_reset_on_last_stop_only, last stop: everything is reset.
#[test]
fn group_last_stop_resets_the_group() {
    let model = run(Model::new(OBS_ENCODER_VIDEO).with_group(1), true);
    assert_eq!(
        model.calls,
        [
            Type,
            GpuAvailable,
            StopRaw,
            LoadGroup,
            LockGroup,
            GroupStarted,
            SetGroupStarted(0),
            ClearStartTimestamp,
            ResetLcm,
            GetReconfig,
            SetReconfig,
            UnlockGroup,
            Shutdown,
            ClearInitialized,
            SetInactive
        ]
    );
    let group = model.group.unwrap();
    assert_eq!(group.started, 0);
    assert_eq!(group.start_timestamp, 0);
    assert_eq!(group.lcm, 1);
    assert_eq!(group.reconfig, Reconfig::default());
}

/// A count already at 0 wraps, as the C's uint32_t, and is not idle.
#[test]
fn group_count_wraps_below_zero() {
    let model = run(Model::new(OBS_ENCODER_AUDIO).with_group(0), false);
    assert!(model.calls.contains(&SetGroupStarted(u32::MAX)));
    assert!(!model.calls.contains(&ClearStartTimestamp));
    let group = model.group.unwrap();
    assert_eq!(group.started, u32::MAX);
    assert_eq!(group.lcm, 6);
}
