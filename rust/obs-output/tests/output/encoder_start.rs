//! Tier 1 for `obs_output::encoder_start` (#6282): the cases of
//! `test/cmocka/test_encoder_start.c` on a model encoder, plus every gate and
//! the order of every read and write.
use obs_output::encoder_start::{Encoder, start};

/// `OBS_ENCODER_AUDIO`, `OBS_ENCODER_VIDEO`.
const AUDIO: i32 = 0;
const VIDEO: i32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Valid,
    CallbackValid,
    LockInit,
    UnlockInit,
    HasData,
    HasMedia,
    Initialize,
    LockCallbacks,
    UnlockCallbacks,
    Count,
    CallbackIdx,
    Push,
    Unpause,
    PauseReset,
    ClearPacketTimes,
    ZeroPts,
    AddConnection,
    Type,
    HasRequestKeyframe,
    RequestKeyframe,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Model {
    encoder: bool,
    callback: bool,
    data: bool,
    /// Whether the plugin data can be created again.
    creates: bool,
    media: bool,
    /// The (callback, parameter) pairs, by id.
    callbacks: Vec<u32>,
    /// The pair being started.
    target: u32,
    encoder_type: i32,
    request_keyframe: bool,
    paused: bool,
    pause_data: bool,
    packet_times: usize,
    cur_pts: i64,
    connections: u32,
    keyframes: u32,
    init_held: bool,
    callbacks_held: bool,
    calls: Vec<Call>,
}

impl Model {
    fn new(callbacks: &[u32], target: u32, encoder_type: i32) -> Self {
        Self {
            encoder: true,
            callback: true,
            data: true,
            creates: true,
            media: true,
            callbacks: callbacks.to_vec(),
            target,
            encoder_type,
            request_keyframe: true,
            paused: true,
            pause_data: true,
            packet_times: 3,
            cur_pts: 42,
            connections: 0,
            keyframes: 0,
            init_held: false,
            callbacks_held: false,
            calls: Vec::new(),
        }
    }

    fn untouched(&self) -> bool {
        self.paused
            && self.pause_data
            && self.packet_times == 3
            && self.cur_pts == 42
            && self.connections == 0
            && self.keyframes == 0
    }
}

impl Encoder for Model {
    fn valid(&mut self) -> bool {
        self.calls.push(Call::Valid);
        self.encoder
    }
    fn callback_valid(&mut self) -> bool {
        self.calls.push(Call::CallbackValid);
        self.callback
    }
    fn lock_init(&mut self) {
        assert!(!self.init_held && !self.callbacks_held);
        self.calls.push(Call::LockInit);
        self.init_held = true;
    }
    fn unlock_init(&mut self) {
        assert!(self.init_held && !self.callbacks_held);
        self.calls.push(Call::UnlockInit);
        self.init_held = false;
    }
    fn has_data(&mut self) -> bool {
        assert!(self.init_held && !self.callbacks_held);
        self.calls.push(Call::HasData);
        self.data
    }
    fn has_media(&mut self) -> bool {
        assert!(self.init_held && !self.callbacks_held);
        self.calls.push(Call::HasMedia);
        self.media
    }
    fn initialize(&mut self) -> bool {
        assert!(self.init_held && !self.callbacks_held && self.media);
        self.calls.push(Call::Initialize);
        self.data = self.creates;
        self.creates
    }
    fn lock_callbacks(&mut self) {
        assert!(self.init_held && !self.callbacks_held);
        self.calls.push(Call::LockCallbacks);
        self.callbacks_held = true;
    }
    fn unlock_callbacks(&mut self) {
        assert!(self.callbacks_held);
        self.calls.push(Call::UnlockCallbacks);
        self.callbacks_held = false;
    }
    fn callback_count(&mut self) -> usize {
        assert!(self.callbacks_held);
        self.calls.push(Call::Count);
        self.callbacks.len()
    }
    fn callback_idx(&mut self) -> usize {
        assert!(self.callbacks_held);
        self.calls.push(Call::CallbackIdx);
        self.callbacks
            .iter()
            .position(|&id| id == self.target)
            .unwrap_or(usize::MAX)
    }
    fn push_callback(&mut self) {
        assert!(self.callbacks_held);
        self.calls.push(Call::Push);
        self.callbacks.push(self.target);
    }
    fn unpause(&mut self) {
        assert!(self.init_held && !self.callbacks_held);
        self.calls.push(Call::Unpause);
        self.paused = false;
    }
    fn pause_reset(&mut self) {
        assert!(self.init_held && !self.callbacks_held);
        self.calls.push(Call::PauseReset);
        self.pause_data = false;
    }
    fn clear_packet_times(&mut self) {
        assert!(self.init_held && !self.callbacks_held);
        self.calls.push(Call::ClearPacketTimes);
        self.packet_times = 0;
    }
    fn zero_pts(&mut self) {
        assert!(self.init_held && !self.callbacks_held);
        self.calls.push(Call::ZeroPts);
        self.cur_pts = 0;
    }
    fn add_connection(&mut self) {
        assert!(self.init_held && !self.callbacks_held);
        self.calls.push(Call::AddConnection);
        self.connections += 1;
    }
    fn encoder_type(&mut self) -> i32 {
        assert!(self.init_held && !self.callbacks_held);
        self.calls.push(Call::Type);
        self.encoder_type
    }
    fn has_request_keyframe(&mut self) -> bool {
        assert!(self.init_held && !self.callbacks_held);
        self.calls.push(Call::HasRequestKeyframe);
        self.request_keyframe
    }
    fn request_keyframe(&mut self) {
        assert!(self.init_held && !self.callbacks_held && self.request_keyframe);
        self.calls.push(Call::RequestKeyframe);
        self.keyframes += 1;
    }
}

fn run(mut model: Model) -> Model {
    start(&mut model);
    assert!(
        !model.init_held && !model.callbacks_held,
        "a mutex left held: {model:?}"
    );
    model
}

use Call::*;

const LOCKED_LOOKUP: [Call; 9] = [
    Valid,
    CallbackValid,
    LockInit,
    HasData,
    HasMedia,
    LockCallbacks,
    Count,
    CallbackIdx,
    Push,
];

#[test]
fn null_encoder_is_refused_first() {
    let mut model = Model::new(&[], 1, VIDEO);
    model.encoder = false;
    model.callback = false;
    let model = run(model);
    assert_eq!(model.calls, [Valid]);
    assert!(model.callbacks.is_empty());
    assert!(model.untouched());
}

#[test]
fn null_callback_is_refused() {
    let mut model = Model::new(&[], 1, VIDEO);
    model.callback = false;
    let model = run(model);
    assert_eq!(model.calls, [Valid, CallbackValid]);
    assert!(model.untouched());
}

/// The plugin data is gone: the last output on the encoder stopped after this
/// one initialized it (#8375). It is created again before anything else, and
/// the start goes on as any first one.
#[test]
fn no_data_initializes_the_encoder_again() {
    let mut model = Model::new(&[], 1, VIDEO);
    model.data = false;
    let model = run(model);
    let mut want = vec![
        Valid,
        CallbackValid,
        LockInit,
        HasData,
        HasMedia,
        Initialize,
    ];
    want.extend(&LOCKED_LOOKUP[5..]);
    want.extend([
        UnlockCallbacks,
        Unpause,
        PauseReset,
        ClearPacketTimes,
        ZeroPts,
        AddConnection,
        UnlockInit,
    ]);
    assert_eq!(model.calls, want);
    assert_eq!(model.callbacks, [1]);
    assert_eq!(model.connections, 1);
}

/// It cannot be created again: the encoder is left alone.
#[test]
fn a_failed_initialization_leaves_the_encoder_alone() {
    let mut model = Model::new(&[], 1, VIDEO);
    model.data = false;
    model.creates = false;
    let model = run(model);
    assert_eq!(
        model.calls,
        [
            Valid,
            CallbackValid,
            LockInit,
            HasData,
            HasMedia,
            Initialize,
            UnlockInit
        ]
    );
    assert!(model.callbacks.is_empty());
    assert!(model.untouched());
}

/// Without media there is nothing to initialize it for.
#[test]
fn no_data_and_no_media_leaves_the_encoder_alone() {
    let mut model = Model::new(&[], 1, VIDEO);
    model.data = false;
    model.media = false;
    let model = run(model);
    assert_eq!(
        model.calls,
        [
            Valid,
            CallbackValid,
            LockInit,
            HasData,
            HasMedia,
            UnlockInit
        ]
    );
    assert!(model.callbacks.is_empty());
    assert!(model.untouched());
}

#[test]
fn no_media_leaves_the_encoder_alone() {
    let mut model = Model::new(&[], 1, VIDEO);
    model.media = false;
    let model = run(model);
    assert_eq!(
        model.calls,
        [
            Valid,
            CallbackValid,
            LockInit,
            HasData,
            HasMedia,
            UnlockInit
        ]
    );
    assert!(model.callbacks.is_empty());
    assert!(model.untouched());
}

/// test_first_start_resets_and_connects: the first callback resets the pause
/// state, the packet times and the pts, then connects; no keyframe request.
#[test]
fn first_start_resets_and_connects() {
    let model = run(Model::new(&[], 1, VIDEO));
    let mut want = LOCKED_LOOKUP.to_vec();
    want.extend([
        UnlockCallbacks,
        Unpause,
        PauseReset,
        ClearPacketTimes,
        ZeroPts,
        AddConnection,
        UnlockInit,
    ]);
    assert_eq!(model.calls, want);
    assert_eq!(model.callbacks, [1]);
    assert!(!model.paused && !model.pause_data);
    assert_eq!((model.packet_times, model.cur_pts), (0, 0));
    assert_eq!((model.connections, model.keyframes), (1, 0));
}

/// The first start of an audio encoder is the same.
#[test]
fn first_audio_start_connects() {
    let model = run(Model::new(&[], 1, AUDIO));
    assert_eq!(model.connections, 1);
    assert_eq!(model.keyframes, 0);
    assert!(!model.calls.contains(&Type));
}

/// test_second_video_start_requests_keyframe: a second output on a running
/// video encoder asks for a keyframe and does not reconnect.
#[test]
fn second_video_start_requests_keyframe() {
    let model = run(Model::new(&[1], 2, VIDEO));
    let mut want = LOCKED_LOOKUP.to_vec();
    want.extend([
        UnlockCallbacks,
        Type,
        HasRequestKeyframe,
        RequestKeyframe,
        UnlockInit,
    ]);
    assert_eq!(model.calls, want);
    assert_eq!(model.callbacks, [1, 2]);
    assert_eq!((model.connections, model.keyframes), (0, 1));
    assert!(model.paused && model.pause_data);
    assert_eq!((model.packet_times, model.cur_pts), (3, 42));
}

/// test_second_video_start_without_keyframe_callback.
#[test]
fn second_video_start_without_keyframe_callback() {
    let mut model = Model::new(&[1], 2, VIDEO);
    model.request_keyframe = false;
    let model = run(model);
    let mut want = LOCKED_LOOKUP.to_vec();
    want.extend([UnlockCallbacks, Type, HasRequestKeyframe, UnlockInit]);
    assert_eq!(model.calls, want);
    assert_eq!(model.callbacks, [1, 2]);
    assert!(model.untouched());
}

/// test_second_audio_start_no_keyframe: the keyframe callback is not even
/// read for an audio encoder.
#[test]
fn second_audio_start_no_keyframe() {
    let model = run(Model::new(&[1], 2, AUDIO));
    let mut want = LOCKED_LOOKUP.to_vec();
    want.extend([UnlockCallbacks, Type, UnlockInit]);
    assert_eq!(model.calls, want);
    assert_eq!(model.callbacks, [1, 2]);
    assert!(model.untouched());
}

/// A callback that is already there is not added again; nothing else
/// happens, and the type is not read.
#[test]
fn repeated_callback_changes_nothing() {
    let model = run(Model::new(&[1, 2], 2, VIDEO));
    assert_eq!(
        model.calls,
        [
            Valid,
            CallbackValid,
            LockInit,
            HasData,
            HasMedia,
            LockCallbacks,
            Count,
            CallbackIdx,
            UnlockCallbacks,
            UnlockInit,
        ]
    );
    assert_eq!(model.callbacks, [1, 2]);
    assert!(model.untouched());
}

/// An unknown encoder type (neither audio nor video) gets no keyframe
/// request: only video asks.
#[test]
fn unknown_type_gets_no_keyframe() {
    let model = run(Model::new(&[1], 2, 7));
    assert_eq!(model.keyframes, 0);
    assert!(!model.calls.contains(&HasRequestKeyframe));
}
