//! Tier 1 (#6293): `full_stop()` on a model encoder. Mirrors the two cases
//! of `test_encoder_full_stop.c` (a raw encoder with started and idle
//! outputs: each started output is force-stopped and gets one NULL packet,
//! the idle one is passed, and the encoder is disconnected without its
//! shutdown), plus the texture encoder (flagged first, outputs stopped, no
//! free or disconnect), no outputs, an output list that grows or shrinks
//! during the walk, and every lock's order.
//!
//! A raw encoder's callbacks are freed before any output stops (#6381): a
//! forced stop of an output that never got a packet ends its capture on a
//! thread (#3739), and that thread's `obs_encoder_stop()` must find no
//! callback left, or the last one shuts the encoder down while the error
//! path disconnects it too.
use obs_encoder::full_stop::{Encoder, full_stop};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    SetGpuFailed,
    LockOutputs,
    ForceStop(u32),
    LockInterleaved(u32),
    NullPacket(u32),
    UnlockInterleaved(u32),
    UnlockOutputs,
    LockCallbacks,
    FreeCallbacks,
    UnlockCallbacks,
    RemoveConnection,
}

#[derive(Clone, Copy, Debug)]
struct Out {
    name: u32,
    active: bool,
}

#[derive(Debug, Default)]
struct Model {
    calls: Vec<Call>,
    gpu: bool,
    gpu_failed: bool,
    outputs: Vec<Out>,
    outputs_locked: bool,
    interleaved_locked: Option<u32>,
    callbacks_locked: bool,
    callbacks: usize,
    /// The callback count each force stop saw.
    callbacks_at_stop: Vec<usize>,
    /// A force stop takes the stopped output off the list (the walk then
    /// passes the next one, as the C index does).
    stop_removes: bool,
    /// A force stop appends an active output (the walk reaches it).
    stop_appends: bool,
}

impl Model {
    fn with(outputs: &[(u32, bool)]) -> Self {
        Self {
            outputs: outputs
                .iter()
                .map(|&(name, active)| Out { name, active })
                .collect(),
            callbacks: 2,
            ..Self::default()
        }
    }
}

impl Encoder for Model {
    type Output = u32;
    fn gpu_encode_available(&mut self) -> bool {
        assert!(!self.outputs_locked);
        self.gpu
    }
    fn set_gpu_encode_failed(&mut self) {
        assert!(!self.outputs_locked);
        self.gpu_failed = true;
        self.calls.push(Call::SetGpuFailed);
    }
    fn lock_outputs(&mut self) {
        assert!(!self.outputs_locked);
        self.outputs_locked = true;
        self.calls.push(Call::LockOutputs);
    }
    fn output_count(&mut self) -> usize {
        assert!(self.outputs_locked);
        self.outputs.len()
    }
    fn output(&mut self, idx: usize) -> u32 {
        assert!(self.outputs_locked);
        self.outputs[idx].name
    }
    fn output_active(&mut self, output: u32) -> bool {
        assert!(self.outputs_locked);
        self.outputs.iter().any(|o| o.name == output && o.active)
    }
    fn force_stop(&mut self, output: u32) {
        assert!(self.outputs_locked);
        assert_eq!(self.interleaved_locked, None);
        self.calls.push(Call::ForceStop(output));
        self.callbacks_at_stop.push(self.callbacks);
        if self.stop_removes {
            self.outputs.retain(|o| o.name != output);
        }
        if self.stop_appends {
            self.stop_appends = false;
            self.outputs.push(Out {
                name: 99,
                active: true,
            });
        }
    }
    fn lock_interleaved(&mut self, output: u32) {
        assert!(self.outputs_locked);
        assert_eq!(self.interleaved_locked, None);
        self.interleaved_locked = Some(output);
        self.calls.push(Call::LockInterleaved(output));
    }
    fn send_null_packet(&mut self, output: u32) {
        assert_eq!(self.interleaved_locked, Some(output));
        self.calls.push(Call::NullPacket(output));
    }
    fn unlock_interleaved(&mut self, output: u32) {
        assert_eq!(self.interleaved_locked, Some(output));
        self.interleaved_locked = None;
        self.calls.push(Call::UnlockInterleaved(output));
    }
    fn unlock_outputs(&mut self) {
        assert!(self.outputs_locked);
        assert_eq!(self.interleaved_locked, None);
        self.outputs_locked = false;
        self.calls.push(Call::UnlockOutputs);
    }
    fn lock_callbacks(&mut self) {
        assert!(!self.outputs_locked);
        assert!(!self.gpu, "a texture encoder keeps its callbacks");
        assert!(!self.callbacks_locked);
        self.callbacks_locked = true;
        self.calls.push(Call::LockCallbacks);
    }
    fn free_callbacks(&mut self) {
        assert!(self.callbacks_locked);
        self.callbacks = 0;
        self.calls.push(Call::FreeCallbacks);
    }
    fn unlock_callbacks(&mut self) {
        assert!(self.callbacks_locked);
        self.callbacks_locked = false;
        self.calls.push(Call::UnlockCallbacks);
    }
    fn remove_connection(&mut self) {
        assert!(!self.outputs_locked);
        assert!(!self.callbacks_locked);
        self.calls.push(Call::RemoveConnection);
    }
}

fn stopped(name: u32) -> [Call; 4] {
    [
        Call::ForceStop(name),
        Call::LockInterleaved(name),
        Call::NullPacket(name),
        Call::UnlockInterleaved(name),
    ]
}

/// A raw encoder's callbacks go first, before the outputs mutex.
const FREE: [Call; 4] = [
    Call::LockCallbacks,
    Call::FreeCallbacks,
    Call::UnlockCallbacks,
    Call::LockOutputs,
];

#[test]
fn raw_encoder_stops_started_outputs_and_disconnects() {
    let mut model = Model::with(&[(1, true), (2, true), (3, false)]);
    full_stop(&mut model);
    let mut expected = FREE.to_vec();
    expected.extend(stopped(1));
    expected.extend(stopped(2));
    expected.push(Call::UnlockOutputs);
    expected.push(Call::RemoveConnection);
    assert_eq!(model.calls, expected);
    assert!(!model.gpu_failed);
    assert_eq!(model.callbacks, 0);
}

/// #6381: no output of a raw encoder is stopped while the encoder still has
/// a callback.
#[test]
fn raw_encoder_has_no_callback_when_its_outputs_stop() {
    let mut model = Model::with(&[(1, true), (2, true), (3, false)]);
    full_stop(&mut model);
    assert_eq!(model.callbacks_at_stop, vec![0, 0]);
}

/// A texture encoder keeps its callbacks: its outputs stop it.
#[test]
fn texture_encoder_outputs_stop_with_their_callbacks() {
    let mut model = Model::with(&[(1, true), (2, true)]);
    model.gpu = true;
    full_stop(&mut model);
    assert_eq!(model.callbacks_at_stop, vec![2, 2]);
}

#[test]
fn idle_outputs_are_passed() {
    let mut model = Model::with(&[(1, false), (2, true), (3, false)]);
    full_stop(&mut model);
    let mut expected = FREE.to_vec();
    expected.extend(stopped(2));
    expected.push(Call::UnlockOutputs);
    expected.push(Call::RemoveConnection);
    assert_eq!(model.calls, expected);
}

#[test]
fn no_outputs_still_disconnects() {
    let mut model = Model::with(&[]);
    full_stop(&mut model);
    let mut expected = FREE.to_vec();
    expected.push(Call::UnlockOutputs);
    expected.push(Call::RemoveConnection);
    assert_eq!(model.calls, expected);
}

#[test]
fn texture_encoder_is_flagged_and_left_connected() {
    let mut model = Model::with(&[(1, true), (2, false)]);
    model.gpu = true;
    full_stop(&mut model);
    let mut expected = vec![Call::SetGpuFailed, Call::LockOutputs];
    expected.extend(stopped(1));
    expected.push(Call::UnlockOutputs);
    assert_eq!(model.calls, expected);
    assert!(model.gpu_failed);
    assert_eq!(model.callbacks, 2);
}

#[test]
fn texture_encoder_without_outputs() {
    let mut model = Model::with(&[]);
    model.gpu = true;
    full_stop(&mut model);
    assert_eq!(
        model.calls,
        vec![Call::SetGpuFailed, Call::LockOutputs, Call::UnlockOutputs]
    );
}

/// The count is read again before each output: an output that leaves the
/// list during its stop moves the next one under the index just passed.
#[test]
fn shrinking_list_is_reread() {
    let mut model = Model::with(&[(1, true), (2, true), (3, true)]);
    model.stop_removes = true;
    full_stop(&mut model);
    let mut expected = FREE.to_vec();
    expected.extend(stopped(1));
    expected.extend(stopped(3));
    expected.push(Call::UnlockOutputs);
    expected.push(Call::RemoveConnection);
    assert_eq!(model.calls, expected);
}

#[test]
fn growing_list_is_reread() {
    let mut model = Model::with(&[(1, true)]);
    model.stop_appends = true;
    full_stop(&mut model);
    let mut expected = FREE.to_vec();
    expected.extend(stopped(1));
    expected.extend(stopped(99));
    expected.push(Call::UnlockOutputs);
    expected.push(Call::RemoveConnection);
    assert_eq!(model.calls, expected);
}
