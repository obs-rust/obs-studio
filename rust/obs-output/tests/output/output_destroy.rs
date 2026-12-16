//! Tier 1 for `obs_output::output_destroy` (#6265): the cases of
//! `test/cmocka/test_output_destroy.c` on a model output, plus a NULL
//! output, a valid idle output, the last error, every slot layout's order
//! and the full order of every step; and an output released while it
//! waits to reconnect, which is stopped too (#6503); and a stop still
//! running on another thread, which ends before anything is freed
//! (#6678).
use obs_output::output_destroy::{Output, destroy};
use obs_output::output_slots::{MAX_OUTPUT_AUDIO_ENCODERS, MAX_OUTPUT_VIDEO_ENCODERS, SlotKind};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    IsNull,
    Remove,
    Log,
    Valid,
    Active,
    Reconnecting,
    Stop(bool, u64),
    /// The wait for running stops, with whether one still ran.
    WaitStopDone(bool),
    Wait,
    Join,
    HasService,
    Unlink,
    HasData,
    /// The plugin's destroy, with whether the service still pointed at the
    /// output and whether the output was still listed.
    Destroy {
        service_linked: bool,
        listed: bool,
    },
    FreePackets,
    HasEncoder(SlotKind, usize),
    RemoveOutput(SlotKind, usize),
    Release(SlotKind, usize),
    HasTrack(usize),
    DestroyTrack(usize),
    FreeKeyframes,
    FreeTimes(usize),
    FreeCallbacks,
    ClearRawAudio,
    DestroySync,
    FreeContext,
    FreeDelay,
    OwnsId,
    FreeId,
    HasError,
    FreeError,
    FreeOutput,
}

#[derive(Debug)]
struct Model {
    null: bool,
    valid: bool,
    active: bool,
    reconnecting: bool,
    /// A stop of the output runs on another thread.
    stop_running: bool,
    service: bool,
    service_linked: bool,
    listed: bool,
    data: bool,
    video: [bool; MAX_OUTPUT_VIDEO_ENCODERS],
    audio: [bool; MAX_OUTPUT_AUDIO_ENCODERS],
    tracks: [bool; MAX_OUTPUT_VIDEO_ENCODERS],
    owns_id: bool,
    error: bool,
    calls: Vec<Call>,
}

impl Model {
    /// A registered, valid, idle output with plugin data and nothing else.
    fn new() -> Self {
        Self {
            null: false,
            valid: true,
            active: false,
            reconnecting: false,
            stop_running: false,
            service: false,
            service_linked: false,
            listed: true,
            data: true,
            video: [false; MAX_OUTPUT_VIDEO_ENCODERS],
            audio: [false; MAX_OUTPUT_AUDIO_ENCODERS],
            tracks: [false; MAX_OUTPUT_VIDEO_ENCODERS],
            owns_id: false,
            error: false,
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

    fn plugin_destroys(&self) -> usize {
        self.count(|c| matches!(c, Call::Destroy { .. }))
    }

    fn stops(&self) -> Vec<Call> {
        self.calls
            .iter()
            .filter(|c| matches!(c, Call::Stop(..)))
            .cloned()
            .collect()
    }
}

impl Output for Model {
    fn is_null(&mut self) -> bool {
        self.calls.push(Call::IsNull);
        self.null
    }
    fn remove_from_list(&mut self) {
        self.calls.push(Call::Remove);
        self.listed = false;
    }
    fn log_destroyed(&mut self) {
        self.calls.push(Call::Log);
    }
    fn valid(&mut self) -> bool {
        self.calls.push(Call::Valid);
        self.valid
    }
    fn active(&mut self) -> bool {
        self.calls.push(Call::Active);
        self.active
    }
    fn reconnecting(&mut self) -> bool {
        self.calls.push(Call::Reconnecting);
        self.reconnecting
    }
    fn actual_stop(&mut self, force: bool, ts: u64) {
        self.calls.push(Call::Stop(force, ts));
        self.active = false;
        self.reconnecting = false;
    }
    fn wait_stop_done(&mut self) {
        self.calls.push(Call::WaitStopDone(self.stop_running));
        self.stop_running = false;
    }
    fn wait_stopping(&mut self) {
        self.calls.push(Call::Wait);
    }
    fn join_end_data_capture(&mut self) {
        self.calls.push(Call::Join);
    }
    fn has_service(&mut self) -> bool {
        self.calls.push(Call::HasService);
        self.service
    }
    fn unlink_service(&mut self) {
        self.calls.push(Call::Unlink);
        self.service_linked = false;
    }
    fn has_data(&mut self) -> bool {
        self.calls.push(Call::HasData);
        self.data
    }
    fn plugin_destroy(&mut self) {
        self.calls.push(Call::Destroy {
            service_linked: self.service_linked,
            listed: self.listed,
        });
    }
    fn free_packets(&mut self) {
        self.calls.push(Call::FreePackets);
    }
    fn has_encoder(&mut self, kind: SlotKind, idx: usize) -> bool {
        self.calls.push(Call::HasEncoder(kind, idx));
        match kind {
            SlotKind::Video => self.video[idx],
            SlotKind::Audio => self.audio[idx],
        }
    }
    fn encoder_remove_output(&mut self, kind: SlotKind, idx: usize) {
        self.calls.push(Call::RemoveOutput(kind, idx));
    }
    fn encoder_release(&mut self, kind: SlotKind, idx: usize) {
        self.calls.push(Call::Release(kind, idx));
    }
    fn has_caption_track(&mut self, idx: usize) -> bool {
        self.calls.push(Call::HasTrack(idx));
        self.tracks[idx]
    }
    fn destroy_caption_track(&mut self, idx: usize) {
        self.calls.push(Call::DestroyTrack(idx));
        self.tracks[idx] = false;
    }
    fn free_keyframe_tracking(&mut self) {
        self.calls.push(Call::FreeKeyframes);
    }
    fn free_packet_times(&mut self, idx: usize) {
        self.calls.push(Call::FreeTimes(idx));
    }
    fn free_pkt_callbacks(&mut self) {
        self.calls.push(Call::FreeCallbacks);
    }
    fn clear_raw_audio_buffers(&mut self) {
        self.calls.push(Call::ClearRawAudio);
    }
    fn destroy_sync(&mut self) {
        self.calls.push(Call::DestroySync);
    }
    fn free_context(&mut self) {
        self.calls.push(Call::FreeContext);
    }
    fn free_delay_data(&mut self) {
        self.calls.push(Call::FreeDelay);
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
    fn free_output(&mut self) {
        self.calls.push(Call::FreeOutput);
    }
}

/// The calls of a destroy, given the model's state before it.
fn expected(m: &Model) -> Vec<Call> {
    let mut calls = vec![Call::IsNull];
    if m.null {
        return calls;
    }
    calls.extend([Call::Remove, Call::Log, Call::Valid]);
    if m.valid {
        calls.push(Call::Active);
        if !m.active {
            calls.push(Call::Reconnecting);
        }
        if m.active || m.reconnecting {
            calls.push(Call::Stop(true, 0));
        }
    }
    calls.extend([
        Call::WaitStopDone(m.stop_running),
        Call::Wait,
        Call::Join,
        Call::HasService,
    ]);
    if m.service {
        calls.push(Call::Unlink);
    }
    calls.push(Call::HasData);
    if m.data {
        calls.push(Call::Destroy {
            service_linked: false,
            listed: false,
        });
    }
    calls.push(Call::FreePackets);
    for idx in 0..MAX_OUTPUT_VIDEO_ENCODERS {
        calls.push(Call::HasEncoder(SlotKind::Video, idx));
        if m.video[idx] {
            calls.push(Call::RemoveOutput(SlotKind::Video, idx));
            calls.push(Call::Release(SlotKind::Video, idx));
        }
        calls.push(Call::HasTrack(idx));
        if m.tracks[idx] {
            calls.push(Call::DestroyTrack(idx));
        }
    }
    for (idx, &has_audio) in m.audio.iter().enumerate().take(MAX_OUTPUT_AUDIO_ENCODERS) {
        calls.push(Call::HasEncoder(SlotKind::Audio, idx));
        if has_audio {
            calls.push(Call::RemoveOutput(SlotKind::Audio, idx));
            calls.push(Call::Release(SlotKind::Audio, idx));
        }
    }
    calls.push(Call::FreeKeyframes);
    calls.extend((0..MAX_OUTPUT_VIDEO_ENCODERS).map(Call::FreeTimes));
    calls.extend([
        Call::FreeCallbacks,
        Call::ClearRawAudio,
        Call::DestroySync,
        Call::FreeContext,
        Call::FreeDelay,
        Call::OwnsId,
    ]);
    if m.owns_id {
        calls.push(Call::FreeId);
    }
    calls.push(Call::HasError);
    if m.error {
        calls.push(Call::FreeError);
    }
    calls.push(Call::FreeOutput);
    calls
}

fn run(mut m: Model) -> Model {
    let want = expected(&m);
    destroy(&mut m);
    assert_eq!(m.calls, want);
    m
}

/// `test_idle_output`: off the list first, the "destroyed" line, no stop,
/// one plugin destroy, then the output is freed.
#[test]
fn idle_output() {
    let m = run(Model::new());
    assert_eq!(m.position(&Call::Remove), 1);
    assert!(m.position(&Call::Log) < m.position(&Call::Wait));
    assert!(m.stops().is_empty());
    assert_eq!(m.plugin_destroys(), 1);
    assert_eq!(m.calls.last(), Some(&Call::FreeOutput));
    assert!(!m.listed);
}

/// `test_neighbours_stay_listed`: the destroy takes off only its own output,
/// once, before anything else happens.
#[test]
fn removed_from_list_once_before_anything() {
    let m = run(Model::new());
    assert_eq!(m.count(|c| *c == Call::Remove), 1);
    assert_eq!(&m.calls[..2], &[Call::IsNull, Call::Remove]);
}

/// `test_active_output_stopped`: a valid active output is force-stopped
/// with ts 0 after the log line, and the stop has finished (wait, join)
/// before the plugin's destroy.
#[test]
fn active_output_stopped() {
    let mut m = Model::new();
    m.active = true;
    let m = run(m);
    assert_eq!(m.stops(), [Call::Stop(true, 0)]);
    let stop = m.position(&Call::Stop(true, 0));
    assert!(m.position(&Call::Log) < stop);
    assert!(stop < m.position(&Call::Wait));
    assert!(m.position(&Call::Wait) < m.position(&Call::Join));
    let destroy = m.position(&Call::Destroy {
        service_linked: false,
        listed: false,
    });
    assert!(m.position(&Call::Join) < destroy);
}

/// #6503: a valid output that waits to reconnect is not active, but it is
/// force-stopped with ts 0 all the same, so the stop ends the reconnect
/// wait and joins its thread before anything is freed. An active output is
/// not asked whether it reconnects.
#[test]
fn reconnecting_output_stopped() {
    let mut m = Model::new();
    m.reconnecting = true;
    let m = run(m);
    assert_eq!(m.stops(), [Call::Stop(true, 0)]);
    let stop = m.position(&Call::Stop(true, 0));
    assert!(m.position(&Call::Reconnecting) < stop);
    assert!(stop < m.position(&Call::Wait));
    let destroy = m.position(&Call::Destroy {
        service_linked: false,
        listed: false,
    });
    assert!(m.position(&Call::Join) < destroy);

    let mut m = Model::new();
    m.active = true;
    m.reconnecting = true;
    let m = run(m);
    assert_eq!(m.stops(), [Call::Stop(true, 0)]);
    assert_eq!(m.count(|c| *c == Call::Reconnecting), 0);
}

/// #6678: a stop of the output that still runs on another thread (and the
/// destroy's own forced stop, left pending for it) has ended before the
/// stopping event's wait, and so before the plugin's destroy and every
/// free, whether the destroy stopped the output itself or not.
#[test]
fn running_stop_ends_before_anything_is_freed() {
    for active in [false, true] {
        let mut m = Model::new();
        m.active = active;
        m.stop_running = true;
        let m = run(m);
        let done = m.position(&Call::WaitStopDone(true));
        if active {
            assert!(m.position(&Call::Stop(true, 0)) < done);
        }
        assert_eq!(done + 1, m.position(&Call::Wait));
        assert!(done < m.plugin_destroy_position());
        assert!(!m.stop_running);
    }
    let m = run(Model::new());
    assert_eq!(m.count(|c| matches!(c, Call::WaitStopDone(_))), 1);
}

/// `test_invalid_output_not_stopped`: an output that is not valid is never
/// stopped, active, reconnecting or not, and its activity is never read.
#[test]
fn invalid_output_not_stopped() {
    for bits in 0..4 {
        let mut m = Model::new();
        m.valid = false;
        m.active = bits & 1 != 0;
        m.reconnecting = bits & 2 != 0;
        let m = run(m);
        assert!(m.stops().is_empty());
        assert_eq!(m.count(|c| *c == Call::Active), 0);
        assert_eq!(m.count(|c| *c == Call::Reconnecting), 0);
        assert_eq!(m.plugin_destroys(), 1);
    }
}

/// A valid output that is not active is not stopped either, but still
/// waits and joins.
#[test]
fn valid_idle_output_not_stopped() {
    let m = run(Model::new());
    assert_eq!(m.count(|c| *c == Call::Active), 1);
    assert!(m.stops().is_empty());
    assert_eq!(m.count(|c| *c == Call::Wait), 1);
    assert_eq!(m.count(|c| *c == Call::Join), 1);
}

/// `test_service_unlinked`: the service no longer points at the output when
/// the plugin's destroy runs.
#[test]
fn service_unlinked() {
    let mut m = Model::new();
    m.service = true;
    m.service_linked = true;
    let m = run(m);
    assert!(!m.service_linked);
    assert!(m.position(&Call::Unlink) < m.plugin_destroy_position());
}

/// Without a service nothing is unlinked.
#[test]
fn no_service_nothing_unlinked() {
    let m = run(Model::new());
    assert_eq!(m.count(|c| *c == Call::Unlink), 0);
}

impl Model {
    fn plugin_destroy_position(&self) -> usize {
        self.calls
            .iter()
            .position(|c| matches!(c, Call::Destroy { .. }))
            .expect("plugin destroy")
    }
}

/// `test_encoders_detached`: the encoders still hold the output during the
/// plugin's destroy; afterwards each slot's encoder lost the output and
/// then the slot's one reference, and each caption track is destroyed after
/// its video slot.
#[test]
fn encoders_detached() {
    let mut m = Model::new();
    m.video[0] = true;
    m.video[1] = true;
    m.tracks[0] = true;
    m.tracks[1] = true;
    m.audio[0] = true;
    m.audio[2] = true;
    let m = run(m);
    let destroy = m.plugin_destroy_position();
    for (kind, idx) in [
        (SlotKind::Video, 0),
        (SlotKind::Video, 1),
        (SlotKind::Audio, 0),
        (SlotKind::Audio, 2),
    ] {
        let remove = m.position(&Call::RemoveOutput(kind, idx));
        let release = m.position(&Call::Release(kind, idx));
        assert!(destroy < remove);
        assert_eq!(remove + 1, release);
        assert_eq!(m.count(|c| *c == Call::Release(kind, idx)), 1);
    }
    assert_eq!(m.count(|c| matches!(c, Call::Release(..))), 4);
    assert!(m.position(&Call::Release(SlotKind::Video, 0)) < m.position(&Call::DestroyTrack(0)));
    assert!(m.position(&Call::DestroyTrack(0)) < m.position(&Call::HasEncoder(SlotKind::Video, 1)));
    assert!(
        m.position(&Call::DestroyTrack(1)) < m.position(&Call::RemoveOutput(SlotKind::Audio, 0))
    );
    assert_eq!(m.tracks, [false; MAX_OUTPUT_VIDEO_ENCODERS]);
}

/// A caption track without an encoder in its slot is still destroyed.
#[test]
fn caption_track_without_encoder_destroyed() {
    let mut m = Model::new();
    m.tracks[9] = true;
    let m = run(m);
    assert_eq!(m.count(|c| matches!(c, Call::DestroyTrack(_))), 1);
    assert_eq!(m.count(|c| matches!(c, Call::Release(..))), 0);
}

/// `test_unregistered_type`: an output whose type is not registered (an
/// owned id, no plugin data) is destroyed without a plugin call, and its
/// owned id is freed.
#[test]
fn unregistered_type() {
    let mut m = Model::new();
    m.data = false;
    m.owns_id = true;
    let m = run(m);
    assert_eq!(m.plugin_destroys(), 0);
    assert_eq!(m.count(|c| *c == Call::FreeId), 1);
    assert!(m.position(&Call::FreeId) < m.position(&Call::FreeOutput));
}

/// A registered type's id is not the output's to free.
#[test]
fn registered_id_kept() {
    let m = run(Model::new());
    assert_eq!(m.count(|c| *c == Call::FreeId), 0);
}

/// The last error is freed when set, before the output.
#[test]
fn last_error_freed() {
    let mut m = Model::new();
    m.error = true;
    let m = run(m);
    assert_eq!(m.count(|c| *c == Call::FreeError), 1);
    assert!(m.position(&Call::FreeError) < m.position(&Call::FreeOutput));
    let m = run(Model::new());
    assert_eq!(m.count(|c| *c == Call::FreeError), 0);
}

/// A NULL output does nothing.
#[test]
fn null_output_does_nothing() {
    let mut m = Model::new();
    m.null = true;
    let m = run(m);
    assert_eq!(m.calls, [Call::IsNull]);
}

/// The frees after the slots run in the original's order, each packet-time
/// array once, and the output itself last.
#[test]
fn frees_in_order() {
    let m = run(Model::new());
    let tail: Vec<Call> = m.calls[m.position(&Call::FreeKeyframes)..].to_vec();
    let mut want = vec![Call::FreeKeyframes];
    want.extend((0..MAX_OUTPUT_VIDEO_ENCODERS).map(Call::FreeTimes));
    want.extend([
        Call::FreeCallbacks,
        Call::ClearRawAudio,
        Call::DestroySync,
        Call::FreeContext,
        Call::FreeDelay,
        Call::OwnsId,
        Call::HasError,
        Call::FreeOutput,
    ]);
    assert_eq!(tail, want);
}

/// Every route: NULL or not, valid, active, reconnecting, a stop running
/// elsewhere, a service, plugin data, an owned id, a last error, over slot
/// layouts, matches the full order.
#[test]
fn every_route_in_order() {
    for bits in 0..1024u32 {
        for layout in 0..4u32 {
            let mut m = Model::new();
            m.null = bits & 1 != 0;
            m.valid = bits & 2 != 0;
            m.active = bits & 4 != 0;
            m.service = bits & 8 != 0;
            m.service_linked = m.service;
            m.data = bits & 16 != 0;
            m.owns_id = bits & 32 != 0;
            m.error = bits & 64 != 0;
            let fill = bits & 128 != 0;
            m.reconnecting = bits & 256 != 0;
            m.stop_running = bits & 512 != 0;
            for i in 0..MAX_OUTPUT_VIDEO_ENCODERS {
                m.video[i] = (i as u32 + layout).is_multiple_of(3) || fill;
                m.tracks[i] = (i as u32 + layout).is_multiple_of(2);
            }
            for (i, slot) in m
                .audio
                .iter_mut()
                .enumerate()
                .take(MAX_OUTPUT_AUDIO_ENCODERS)
            {
                *slot = (i as u32 + layout) % 2 == 1 || fill;
            }
            let m = run(m);
            if !m.null {
                assert_eq!(m.calls.last(), Some(&Call::FreeOutput));
                assert!(!m.service_linked);
            }
        }
    }
}
