//! Tier 1 for `obs_output::encoder_add_connection` (#6307): the cases of
//! `test/cmocka/test_encoder_add_connection.c` on a model encoder (an audio
//! encoder connected to its mix and active; two grouped video encoders with
//! divisors 2 and 3, where the unset LCM becomes 1, then 2, then 6, and only
//! the second start puts the group on the ready list), plus the GPU and raw
//! video routes, an unknown type, a wrapping count and the order of every
//! read and write.
use obs_output::encoder_add_connection::{Encoder, add_connection};
use obs_output::encoder_bind::OBS_ENCODER_AUDIO;

const OBS_ENCODER_VIDEO: i32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Type,
    ConnectAudio,
    VideoInfo,
    GpuAvailable,
    StartGpu,
    StartRaw,
    LoadGroup,
    LockGroup,
    DivisorsLcm,
    SetDivisorsLcm(u32),
    FrameRateDivisor,
    GroupStarted,
    SetGroupStarted(u32),
    GroupEncoders,
    UnlockGroup,
    AddReadyGroup,
    SetActive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Group {
    lcm: u32,
    started: u32,
    encoders: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Model {
    encoder_type: i32,
    gpu: bool,
    divisor: u32,
    group: Option<Group>,
    info_taken: bool,
    loaded: bool,
    group_held: bool,
    ready_entries: u32,
    active: bool,
    calls: Vec<Call>,
}

impl Model {
    fn new(encoder_type: i32) -> Self {
        Self {
            encoder_type,
            gpu: false,
            divisor: 1,
            group: None,
            info_taken: false,
            loaded: false,
            group_held: false,
            ready_entries: 0,
            active: false,
            calls: Vec::new(),
        }
    }

    fn with_group(mut self, lcm: u32, started: u32, encoders: usize) -> Self {
        self.group = Some(Group {
            lcm,
            started,
            encoders,
        });
        self
    }

    fn held_group(&mut self) -> &mut Group {
        assert!(self.loaded && self.group_held, "group used unlocked");
        self.group.as_mut().expect("loaded group")
    }

    fn connected(&self) -> bool {
        self.calls
            .iter()
            .any(|c| matches!(c, ConnectAudio | StartGpu | StartRaw))
    }
}

use Call::*;

impl Encoder for Model {
    fn encoder_type(&mut self) -> i32 {
        self.calls.push(Type);
        self.encoder_type
    }
    fn connect_audio(&mut self) {
        assert!(!self.group_held);
        self.calls.push(ConnectAudio);
    }
    fn video_info(&mut self) {
        assert!(!self.group_held);
        self.calls.push(VideoInfo);
        self.info_taken = true;
    }
    fn gpu_encode_available(&mut self) -> bool {
        assert!(self.info_taken, "GPU test before the video info");
        self.calls.push(GpuAvailable);
        self.gpu
    }
    fn start_gpu_encode(&mut self) {
        assert!(!self.group_held);
        self.calls.push(StartGpu);
    }
    fn start_raw_video(&mut self) {
        assert!(self.info_taken, "raw video started without its info");
        assert!(!self.group_held);
        self.calls.push(StartRaw);
    }
    fn load_group(&mut self) -> bool {
        assert!(self.connected(), "group read before the connect");
        self.calls.push(LoadGroup);
        self.loaded = true;
        self.group.is_some()
    }
    fn lock_group(&mut self) {
        assert!(self.loaded && !self.group_held);
        self.calls.push(LockGroup);
        self.group_held = true;
    }
    fn divisors_lcm(&mut self) -> u32 {
        self.calls.push(DivisorsLcm);
        self.held_group().lcm
    }
    fn set_divisors_lcm(&mut self, lcm: u32) {
        self.calls.push(SetDivisorsLcm(lcm));
        self.held_group().lcm = lcm;
    }
    fn frame_rate_divisor(&mut self) -> u32 {
        self.calls.push(FrameRateDivisor);
        self.divisor
    }
    fn group_started(&mut self) -> u32 {
        self.calls.push(GroupStarted);
        self.held_group().started
    }
    fn set_group_started(&mut self, started: u32) {
        self.calls.push(SetGroupStarted(started));
        self.held_group().started = started;
    }
    fn group_encoders(&mut self) -> usize {
        self.calls.push(GroupEncoders);
        self.held_group().encoders
    }
    fn unlock_group(&mut self) {
        assert!(self.group_held);
        self.calls.push(UnlockGroup);
        self.group_held = false;
    }
    fn add_ready_group(&mut self) {
        assert!(!self.group_held, "ready list entry under the group mutex");
        self.calls.push(AddReadyGroup);
        self.ready_entries += 1;
    }
    fn set_active(&mut self) {
        assert!(!self.group_held);
        self.calls.push(SetActive);
        self.active = true;
    }
}

fn run(mut model: Model) -> Model {
    add_connection(&mut model);
    assert!(!model.group_held, "group mutex left held: {model:?}");
    assert!(model.active);
    assert_eq!(model.calls.last(), Some(&SetActive));
    model
}

/// test_audio_connects_to_mix: the audio mix is connected and the encoder
/// goes active; no video info and no GPU test.
#[test]
fn audio_encoder_connects_to_its_mix() {
    let model = run(Model::new(OBS_ENCODER_AUDIO));
    assert_eq!(model.calls, [Type, ConnectAudio, LoadGroup, SetActive]);
}

#[test]
fn raw_video_encoder_starts_its_raw_video_with_its_info() {
    let model = run(Model::new(OBS_ENCODER_VIDEO));
    assert_eq!(
        model.calls,
        [
            Type,
            VideoInfo,
            GpuAvailable,
            StartRaw,
            LoadGroup,
            SetActive
        ]
    );
}

/// The video info is taken even when the GPU encode is used (the plugin's
/// `get_video_info` runs either way, as in C).
#[test]
fn texture_encoder_starts_its_gpu_encode() {
    let mut model = Model::new(OBS_ENCODER_VIDEO);
    model.gpu = true;
    let model = run(model);
    assert_eq!(
        model.calls,
        [
            Type,
            VideoInfo,
            GpuAvailable,
            StartGpu,
            LoadGroup,
            SetActive
        ]
    );
}

/// Any type that is not audio takes the video route, as the C's
/// `!= OBS_ENCODER_AUDIO`.
#[test]
fn unknown_type_takes_the_video_route() {
    let model = run(Model::new(42));
    assert_eq!(&model.calls[..4], [Type, VideoInfo, GpuAvailable, StartRaw]);
}

/// test_group_lcm_and_ready, first start (divisor 2, group of two): the
/// unset LCM becomes 1, then lcm(1, 2) = 2; one started, not ready.
#[test]
fn group_first_start_sets_the_lcm_and_counts() {
    let mut model = Model::new(OBS_ENCODER_VIDEO).with_group(0, 0, 2);
    model.divisor = 2;
    let model = run(model);
    assert_eq!(
        model.calls,
        [
            Type,
            VideoInfo,
            GpuAvailable,
            StartRaw,
            LoadGroup,
            LockGroup,
            DivisorsLcm,
            SetDivisorsLcm(1),
            DivisorsLcm,
            FrameRateDivisor,
            SetDivisorsLcm(2),
            GroupStarted,
            SetGroupStarted(1),
            GroupEncoders,
            UnlockGroup,
            SetActive
        ]
    );
    assert_eq!(
        model.group,
        Some(Group {
            lcm: 2,
            started: 1,
            encoders: 2
        })
    );
    assert_eq!(model.ready_entries, 0);
}

/// test_group_lcm_and_ready, second start (divisor 3): LCM 6, two started,
/// the group goes on the ready list once, after the unlock.
#[test]
fn group_last_start_puts_the_group_on_the_ready_list() {
    let mut model = Model::new(OBS_ENCODER_VIDEO).with_group(2, 1, 2);
    model.divisor = 3;
    let model = run(model);
    assert_eq!(
        model.calls,
        [
            Type,
            VideoInfo,
            GpuAvailable,
            StartRaw,
            LoadGroup,
            LockGroup,
            DivisorsLcm,
            DivisorsLcm,
            FrameRateDivisor,
            SetDivisorsLcm(6),
            GroupStarted,
            SetGroupStarted(2),
            GroupEncoders,
            UnlockGroup,
            AddReadyGroup,
            SetActive
        ]
    );
    assert_eq!(
        model.group,
        Some(Group {
            lcm: 6,
            started: 2,
            encoders: 2
        })
    );
    assert_eq!(model.ready_entries, 1);
}

/// After both stopped (LCM back to 1), a lone start of the divisor 3
/// encoder gives LCM 3 and no ready entry.
#[test]
fn group_restart_after_reset_takes_its_own_divisor() {
    let mut model = Model::new(OBS_ENCODER_VIDEO).with_group(1, 0, 2);
    model.divisor = 3;
    let model = run(model);
    assert!(!model.calls.contains(&SetDivisorsLcm(1)));
    assert_eq!(model.group.as_ref().map(|g| g.lcm), Some(3));
    assert_eq!(model.ready_entries, 0);
}

/// A one-encoder group is ready on its first start; an audio encoder in a
/// group takes the same group steps.
#[test]
fn single_audio_encoder_group_is_ready_at_once() {
    let model = run(Model::new(OBS_ENCODER_AUDIO).with_group(0, 0, 1));
    assert_eq!(model.ready_entries, 1);
    assert_eq!(
        model.group.as_ref().map(|g| (g.lcm, g.started)),
        Some((1, 1))
    );
}

/// A count past the group's size (a stale count) is still ready, and a count
/// at u32::MAX wraps to 0, as the C's uint32_t, which is ready only for an
/// empty group.
#[test]
fn group_count_overflow_and_stale_counts() {
    let model = run(Model::new(OBS_ENCODER_VIDEO).with_group(4, 5, 2));
    assert_eq!(model.ready_entries, 1);
    let model = run(Model::new(OBS_ENCODER_VIDEO).with_group(4, u32::MAX, 2));
    assert!(model.calls.contains(&SetGroupStarted(0)));
    assert_eq!(model.ready_entries, 0);
    let model = run(Model::new(OBS_ENCODER_VIDEO).with_group(4, u32::MAX, 0));
    assert_eq!(model.ready_entries, 1);
}
