//! Tier 1 for `obs_encoder::destroy` (#6271): the cases of
//! `test/cmocka/test_encoder_destroy.c` on a model encoder, plus a NULL
//! encoder, the owned frees, a list whose length changes during the walk
//! and the full order of every step.
use obs_encoder::destroy::{Encoder, destroy};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    IsNull,
    Lock,
    Count,
    /// An output loses the encoder: its index, and whether the outputs
    /// mutex was held.
    Remove(usize, bool),
    FreeOutputs,
    Unlock,
    Log,
    LeaveGroup,
    FreeAudio,
    HasData,
    /// The plugin's destroy, with the outputs still listed, whether the
    /// encoder was still in its group and still on the core list.
    Destroy {
        outputs: usize,
        grouped: bool,
        listed: bool,
    },
    FreeCallbacks,
    FreeRoi,
    FreePacketTimes,
    DestroyMutexes,
    FreeContext,
    OwnsId,
    FreeId,
    HasError,
    FreeError,
    HasFps,
    FreeFps,
    FreeEncoder,
}

#[derive(Debug)]
struct Model {
    null: bool,
    outputs: usize,
    /// Each removal shrinks the list by this many (C re-reads its length).
    shrink: usize,
    locked: bool,
    grouped: bool,
    listed: bool,
    data: bool,
    owns_id: bool,
    error: bool,
    fps: bool,
    calls: Vec<Call>,
}

impl Model {
    /// An initialized encoder of a registered type, in no output or group.
    fn new() -> Self {
        Self {
            null: false,
            outputs: 0,
            shrink: 0,
            locked: false,
            grouped: false,
            listed: true,
            data: true,
            owns_id: false,
            error: false,
            fps: false,
            calls: Vec::new(),
        }
    }

    fn position(&self, call: &Call) -> usize {
        self.calls
            .iter()
            .position(|c| c == call)
            .unwrap_or_else(|| panic!("{call:?} not called: {:?}", self.calls))
    }

    fn count(&self, f: impl Fn(&Call) -> bool) -> usize {
        self.calls.iter().filter(|c| f(c)).count()
    }

    fn plugin_destroys(&self) -> Vec<Call> {
        self.calls
            .iter()
            .filter(|c| matches!(c, Call::Destroy { .. }))
            .cloned()
            .collect()
    }

    fn plugin_destroy_position(&self) -> usize {
        self.calls
            .iter()
            .position(|c| matches!(c, Call::Destroy { .. }))
            .expect("plugin destroy")
    }
}

impl Encoder for Model {
    fn is_null(&mut self) -> bool {
        self.calls.push(Call::IsNull);
        self.null
    }
    fn lock_outputs(&mut self) {
        self.calls.push(Call::Lock);
        self.locked = true;
    }
    fn output_count(&mut self) -> usize {
        self.calls.push(Call::Count);
        self.outputs
    }
    fn remove_from_output(&mut self, idx: usize) {
        assert!(idx < self.outputs, "output {idx} of {}", self.outputs);
        self.calls.push(Call::Remove(idx, self.locked));
        self.outputs = self.outputs.saturating_sub(self.shrink);
    }
    fn free_outputs(&mut self) {
        self.calls.push(Call::FreeOutputs);
        self.outputs = 0;
    }
    fn unlock_outputs(&mut self) {
        self.calls.push(Call::Unlock);
        self.locked = false;
    }
    fn log_destroyed(&mut self) {
        self.calls.push(Call::Log);
    }
    fn leave_group(&mut self) {
        self.calls.push(Call::LeaveGroup);
        self.grouped = false;
    }
    fn free_audio_buffers(&mut self) {
        self.calls.push(Call::FreeAudio);
    }
    fn has_data(&mut self) -> bool {
        self.calls.push(Call::HasData);
        self.data
    }
    fn plugin_destroy(&mut self) {
        self.calls.push(Call::Destroy {
            outputs: self.outputs,
            grouped: self.grouped,
            listed: self.listed,
        });
    }
    fn free_callbacks(&mut self) {
        self.calls.push(Call::FreeCallbacks);
    }
    fn free_roi(&mut self) {
        self.calls.push(Call::FreeRoi);
    }
    fn free_packet_times(&mut self) {
        self.calls.push(Call::FreePacketTimes);
    }
    fn destroy_mutexes(&mut self) {
        self.calls.push(Call::DestroyMutexes);
    }
    fn free_context(&mut self) {
        self.calls.push(Call::FreeContext);
        self.listed = false;
    }
    fn owns_info_id(&mut self) -> bool {
        self.calls.push(Call::OwnsId);
        self.owns_id
    }
    fn free_info_id(&mut self) {
        self.calls.push(Call::FreeId);
    }
    fn has_last_error(&mut self) -> bool {
        self.calls.push(Call::HasError);
        self.error
    }
    fn free_last_error(&mut self) {
        self.calls.push(Call::FreeError);
    }
    fn has_fps_override(&mut self) -> bool {
        self.calls.push(Call::HasFps);
        self.fps
    }
    fn free_fps_override(&mut self) {
        self.calls.push(Call::FreeFps);
    }
    fn free_encoder(&mut self) {
        self.calls.push(Call::FreeEncoder);
    }
}

/// The calls of a destroy, given the model's state before it.
fn expected(m: &Model) -> Vec<Call> {
    let mut calls = vec![Call::IsNull];
    if m.null {
        return calls;
    }
    calls.push(Call::Lock);
    let mut outputs = m.outputs;
    let mut idx = 0;
    loop {
        calls.push(Call::Count);
        if idx >= outputs {
            break;
        }
        calls.push(Call::Remove(idx, true));
        outputs = outputs.saturating_sub(m.shrink);
        idx += 1;
    }
    calls.extend([
        Call::FreeOutputs,
        Call::Unlock,
        Call::Log,
        Call::LeaveGroup,
        Call::FreeAudio,
        Call::HasData,
    ]);
    if m.data {
        calls.push(Call::Destroy {
            outputs: 0,
            grouped: false,
            listed: true,
        });
    }
    calls.extend([
        Call::FreeCallbacks,
        Call::FreeRoi,
        Call::FreePacketTimes,
        Call::DestroyMutexes,
        Call::FreeContext,
        Call::OwnsId,
    ]);
    if m.owns_id {
        calls.push(Call::FreeId);
    }
    calls.push(Call::HasError);
    if m.error {
        calls.push(Call::FreeError);
    }
    calls.push(Call::HasFps);
    if m.fps {
        calls.push(Call::FreeFps);
    }
    calls.push(Call::FreeEncoder);
    calls
}

fn run(mut m: Model) -> Model {
    let want = expected(&m);
    destroy(&mut m);
    assert_eq!(m.calls, want);
    m
}

/// `test_initialized_encoder`: the "destroyed" line comes before the
/// plugin's destroy, which runs once while the encoder is still on the core
/// list; the encoder is taken off it afterwards and freed last.
#[test]
fn initialized_encoder() {
    let m = run(Model::new());
    assert!(m.position(&Call::Log) < m.plugin_destroy_position());
    assert_eq!(
        m.plugin_destroys(),
        [Call::Destroy {
            outputs: 0,
            grouped: false,
            listed: true,
        }]
    );
    assert!(m.plugin_destroy_position() < m.position(&Call::FreeContext));
    assert!(!m.listed);
    assert_eq!(m.calls.last(), Some(&Call::FreeEncoder));
}

/// `test_neighbours_stay_listed`: the encoder leaves the core list once,
/// through its context, and only after the plugin's destroy.
#[test]
fn leaves_the_list_once_through_its_context() {
    let m = run(Model::new());
    assert_eq!(m.count(|c| *c == Call::FreeContext), 1);
    assert!(m.position(&Call::DestroyMutexes) < m.position(&Call::FreeContext));
}

/// `test_uninitialized_encoder` and `test_unregistered_type`: an encoder
/// without plugin data gets no plugin call; an unregistered type's owned id
/// is freed before the encoder.
#[test]
fn no_plugin_data_no_plugin_call() {
    for owns_id in [false, true] {
        let mut m = Model::new();
        m.data = false;
        m.owns_id = owns_id;
        let m = run(m);
        assert!(m.plugin_destroys().is_empty());
        assert_eq!(m.count(|c| *c == Call::FreeId), usize::from(owns_id));
        if owns_id {
            assert!(m.position(&Call::FreeId) < m.position(&Call::FreeEncoder));
        }
    }
}

/// `test_outputs_lose_encoder`: every listed output loses the encoder, in
/// order and under the outputs mutex, and the list is empty and the mutex
/// released before the "destroyed" line and the plugin's destroy.
#[test]
fn outputs_lose_encoder() {
    let mut m = Model::new();
    m.outputs = 3;
    let m = run(m);
    let removes: Vec<Call> = m
        .calls
        .iter()
        .filter(|c| matches!(c, Call::Remove(..)))
        .cloned()
        .collect();
    assert_eq!(
        removes,
        [
            Call::Remove(0, true),
            Call::Remove(1, true),
            Call::Remove(2, true)
        ]
    );
    assert!(m.position(&Call::Lock) < m.position(&Call::Remove(0, true)));
    assert!(m.position(&Call::Remove(2, true)) < m.position(&Call::FreeOutputs));
    assert!(m.position(&Call::FreeOutputs) < m.position(&Call::Unlock));
    assert!(m.position(&Call::Unlock) < m.position(&Call::Log));
    assert!(!m.locked);
}

/// `test_group_left`: the encoder has left its group before the plugin's
/// destroy, after the "destroyed" line.
#[test]
fn group_left() {
    let mut m = Model::new();
    m.grouped = true;
    let m = run(m);
    assert!(m.position(&Call::Log) < m.position(&Call::LeaveGroup));
    assert!(m.position(&Call::LeaveGroup) < m.position(&Call::FreeAudio));
    assert!(!m.grouped);
}

/// The C loop re-reads the list's length before each output: a list that
/// shrinks during the walk stops early, never past its end.
#[test]
fn shrinking_list_rereads_length() {
    let mut m = Model::new();
    m.outputs = 4;
    m.shrink = 1;
    let m = run(m);
    assert_eq!(m.count(|c| matches!(c, Call::Remove(..))), 2);
    assert_eq!(m.count(|c| *c == Call::Count), 3);
}

/// An empty list still takes and releases the mutex and frees the list.
#[test]
fn empty_list_still_locked_and_freed() {
    let m = run(Model::new());
    assert_eq!(
        &m.calls[..5],
        &[
            Call::IsNull,
            Call::Lock,
            Call::Count,
            Call::FreeOutputs,
            Call::Unlock
        ]
    );
}

/// The last error and the frame rate override are freed only when set,
/// before the encoder.
#[test]
fn owned_frees_only_when_set() {
    let mut m = Model::new();
    m.error = true;
    m.fps = true;
    let m = run(m);
    assert!(m.position(&Call::FreeError) < m.position(&Call::FreeFps));
    assert!(m.position(&Call::FreeFps) < m.position(&Call::FreeEncoder));
    let m = run(Model::new());
    assert_eq!(m.count(|c| matches!(c, Call::FreeError | Call::FreeFps)), 0);
}

/// A NULL encoder does nothing.
#[test]
fn null_encoder_does_nothing() {
    let mut m = Model::new();
    m.null = true;
    let m = run(m);
    assert_eq!(m.calls, [Call::IsNull]);
}

/// Every route: NULL or not, plugin data, an owned id, a last error, a
/// frame rate override, over list lengths and shrink rates.
#[test]
fn every_route_in_order() {
    for bits in 0..32u32 {
        for outputs in 0..5 {
            for shrink in 0..3 {
                let mut m = Model::new();
                m.null = bits & 1 != 0;
                m.data = bits & 2 != 0;
                m.owns_id = bits & 4 != 0;
                m.error = bits & 8 != 0;
                m.fps = bits & 16 != 0;
                m.outputs = outputs;
                m.shrink = shrink;
                m.grouped = outputs % 2 == 1;
                let m = run(m);
                if !m.null {
                    assert_eq!(m.calls.last(), Some(&Call::FreeEncoder));
                    assert!(!m.locked && !m.grouped && !m.listed);
                }
            }
        }
    }
}
