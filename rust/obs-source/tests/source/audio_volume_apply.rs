//! Tier 1: `obs_source::audio_volume_apply` over a recording model of the
//! source's fields, queue, mutex and buffers, mirroring the
//! `test_source_audio_volume_apply` cases one access at a time: the first
//! action copied under the mutex, the due check against the tick's length,
//! skip, clear or multiply with `audio_mixers` read once per mix (a tick
//! clear covers only the active mixes, a custom render the full buffer,
//! #3194), and for
//! due actions the clamp, frame and stop, the erase before the apply, the
//! volume per frame and `get_source_volume()` at each applied action's
//! (clamped) timestamp under the mutex, then the multiply of the source's
//! mixes channel by channel after it is released.
use obs_source::audio_volume_apply::{
    Action, ActionKind, FRAMES, Host, MAX_AUDIO_MIXES, apply_audio_action, apply_audio_actions,
    apply_audio_volume, duration,
};
use std::cell::RefCell;

const RATE: usize = 48_000;
const MS: u64 = 1_000_000;
const TS: u64 = 10_000 * MS;
/// `conv_frames_to_time(48000, 1024)`.
const TICK: u64 = 21_333_333;

/// A timestamp at a frame of the tick that is a multiple of 48.
const fn at(frame: u64) -> u64 {
    TS + frame * MS / 48
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Event {
    Lock,
    Unlock,
    Count,
    Action(usize),
    Erase(usize),
    AudioTs,
    AudioMixers,
    SourceVolume(u64),
    SetVolume(f32),
    SetMuted(bool),
    SetPtt(bool),
    SetPtm(bool),
    Clear,
    ClearMix(usize, usize),
    MulBlock(usize, usize, f32),
    MulData(usize, usize),
}

#[derive(Debug, Clone, Default)]
struct State {
    queue: Vec<Action>,
    audio_ts: u64,
    audio_mixers: u32,
    volume: f32,
    muted: bool,
    ptt: bool,
    ptm: bool,
    locked: bool,
    /// `source->info.audio_render != NULL`: the custom render path.
    custom: bool,
}

struct Model {
    state: RefCell<State>,
    events: RefCell<Vec<Event>>,
    /// The volume array of each `MulData`, in order.
    vol_data: RefCell<Vec<Vec<f32>>>,
}

impl Model {
    fn new(state: State) -> Self {
        Model {
            state: RefCell::new(state),
            events: RefCell::new(Vec::new()),
            vol_data: RefCell::new(Vec::new()),
        }
    }
    fn push(&self, event: Event) {
        self.events.borrow_mut().push(event);
    }
    fn events(&self) -> Vec<Event> {
        std::mem::take(&mut self.events.borrow_mut())
    }
    fn locked(&self) -> bool {
        self.state.borrow().locked
    }
}

impl Host for Model {
    type Source = ();
    fn lock_actions(&self, (): ()) {
        assert!(!self.locked(), "locked twice");
        self.state.borrow_mut().locked = true;
        self.push(Event::Lock);
    }
    fn unlock_actions(&self, (): ()) {
        assert!(self.locked(), "unlocked while not held");
        self.state.borrow_mut().locked = false;
        self.push(Event::Unlock);
    }
    fn action_count(&self, (): ()) -> usize {
        assert!(self.locked(), "queue read without the mutex");
        self.push(Event::Count);
        self.state.borrow().queue.len()
    }
    fn action(&self, (): (), index: usize) -> Action {
        assert!(self.locked(), "queue read without the mutex");
        self.push(Event::Action(index));
        self.state.borrow().queue[index]
    }
    fn erase_action(&self, (): (), index: usize) {
        assert!(self.locked(), "queue written without the mutex");
        self.push(Event::Erase(index));
        self.state.borrow_mut().queue.remove(index);
    }
    fn audio_ts(&self, (): ()) -> u64 {
        self.push(Event::AudioTs);
        self.state.borrow().audio_ts
    }
    fn audio_mixers(&self, (): ()) -> u32 {
        self.push(Event::AudioMixers);
        self.state.borrow().audio_mixers
    }
    fn has_audio_render(&self, (): ()) -> bool {
        self.state.borrow().custom
    }
    /// A stand-in for `get_source_volume()`: 0 when muted or push-to-mute
    /// is pressed, else the volume.
    fn source_volume(&self, (): (), os_time: u64) -> f32 {
        self.push(Event::SourceVolume(os_time));
        let s = self.state.borrow();
        if s.muted || s.ptm { 0.0 } else { s.volume }
    }
    fn set_volume(&self, (): (), volume: f32) {
        self.push(Event::SetVolume(volume));
        self.state.borrow_mut().volume = volume;
    }
    fn set_muted(&self, (): (), muted: bool) {
        self.push(Event::SetMuted(muted));
        self.state.borrow_mut().muted = muted;
    }
    fn set_push_to_talk_pressed(&self, (): (), pressed: bool) {
        self.push(Event::SetPtt(pressed));
        self.state.borrow_mut().ptt = pressed;
    }
    fn set_push_to_mute_pressed(&self, (): (), pressed: bool) {
        self.push(Event::SetPtm(pressed));
        self.state.borrow_mut().ptm = pressed;
    }
    fn clear_output(&self, (): ()) {
        assert!(!self.locked(), "cleared under the actions mutex");
        self.push(Event::Clear);
    }
    fn clear_output_mix(&self, (): (), mix: usize, samples: usize) {
        assert!(!self.locked(), "cleared under the actions mutex");
        self.push(Event::ClearMix(mix, samples));
    }
    fn mul_block(&self, (): (), mix: usize, samples: usize, vol: f32) {
        assert!(!self.locked(), "multiplied under the actions mutex");
        self.push(Event::MulBlock(mix, samples, vol));
    }
    fn mul_data(&self, (): (), mix: usize, channel: usize, vol_data: &[f32; FRAMES]) {
        assert!(!self.locked(), "multiplied under the actions mutex");
        self.push(Event::MulData(mix, channel));
        self.vol_data.borrow_mut().push(vol_data.to_vec());
    }
}

fn vol(timestamp: u64, v: f32) -> Action {
    Action {
        timestamp,
        kind: ActionKind::Volume(v),
    }
}

fn state(volume: f32, audio_mixers: u32, queue: Vec<Action>) -> State {
    State {
        queue,
        audio_ts: TS,
        audio_mixers,
        volume,
        ..State::default()
    }
}

/// The events of reading `audio_mixers` for each mix, with `chosen`'s
/// events after the mixes it picks.
fn per_mix(chosen: impl Fn(usize) -> Vec<Event>) -> Vec<Event> {
    let mut events = Vec::new();
    for mix in 0..MAX_AUDIO_MIXES {
        events.push(Event::AudioMixers);
        events.extend(chosen(mix));
    }
    events
}

/// A volume array of `(start, volume)` segments.
fn curve(segs: &[(usize, f32)]) -> Vec<f32> {
    (0..FRAMES)
        .map(|frame| {
            segs.iter()
                .rev()
                .find(|(start, _)| *start <= frame)
                .map_or(segs[0].1, |(_, v)| *v)
        })
        .collect()
}

#[test]
fn duration_is_conv_frames_to_time() {
    assert_eq!(duration(RATE), TICK);
    assert_eq!(duration(44_100), 23_219_954);
    assert_eq!(duration(1), 1_024_000_000_000);
    assert_eq!(duration(0), 0);
    assert_eq!(duration(usize::MAX), 0);
    assert_eq!(duration(1_024_000_000_000), 1);
}

#[test]
fn nothing_queued_volume_one_skips() {
    let m = Model::new(state(1.0, 0x3f, vec![]));
    apply_audio_volume(&m, (), 0x15, 2, RATE);
    assert_eq!(
        m.events(),
        [
            Event::Lock,
            Event::Count,
            Event::Unlock,
            Event::AudioTs,
            Event::SourceVolume(TS)
        ]
    );
}

#[test]
fn volume_multiplies_the_mixes_of_the_source_and_the_tick() {
    let m = Model::new(state(0.5, 0b00_0111, vec![]));
    apply_audio_volume(&m, (), 0b01_0101, 2, RATE);
    let mut want = vec![
        Event::Lock,
        Event::Count,
        Event::Unlock,
        Event::AudioTs,
        Event::SourceVolume(TS),
    ];
    want.extend(per_mix(|mix| match mix {
        0 | 2 => vec![Event::MulBlock(mix, 2 * FRAMES, 0.5)],
        _ => vec![],
    }));
    assert_eq!(m.events(), want);
}

#[test]
fn the_block_is_the_frames_times_the_channels() {
    for channels in [1, 2, 6, 8] {
        let m = Model::new(state(2.0, 1, vec![]));
        apply_audio_volume(&m, (), 1, channels, RATE);
        assert!(
            m.events()
                .contains(&Event::MulBlock(0, FRAMES * channels, 2.0))
        );
    }
}

#[test]
fn nan_multiplies() {
    let m = Model::new(state(f32::NAN, 1, vec![]));
    apply_audio_volume(&m, (), 1, 2, RATE);
    let events = m.events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, Event::MulBlock(0, 2048, v) if v.is_nan()))
    );
}

#[test]
fn zero_volume_or_no_tick_mixers_clears_only_the_active_mixes() {
    for (volume, mixers, audio_mixers) in [
        (0.0, 0x3f, 0x3f),
        (-0.0, 0x3f, 0x3f),
        (0.5, 0, 0x3f),
        (0.0, 0x15, 0x2a),
    ] {
        let m = Model::new(state(volume, audio_mixers, vec![]));
        apply_audio_volume(&m, (), mixers, 2, RATE);
        let active = audio_mixers & mixers;
        let mut want = vec![
            Event::Lock,
            Event::Count,
            Event::Unlock,
            Event::AudioTs,
            Event::SourceVolume(TS),
        ];
        want.extend(per_mix(|mix| {
            if active & (1 << mix) != 0 {
                vec![Event::ClearMix(mix, 2 * FRAMES)]
            } else {
                vec![]
            }
        }));
        assert_eq!(m.events(), want, "{volume} {mixers} {audio_mixers:#x}");
    }
}

/// #3194: the tick path already cleared every mix it left inactive, so a
/// muted source only has to clear the mixes it is on. A custom render keeps
/// the full clear: its callback can write every mix.
#[test]
fn muted_tick_clears_only_the_mixes_it_is_on() {
    let mut s = state(0.0, 0b10_0101, vec![]);
    s.muted = true;
    let m = Model::new(s);
    apply_audio_volume(&m, (), 0b00_0111, 2, RATE);
    let mut want = vec![
        Event::Lock,
        Event::Count,
        Event::Unlock,
        Event::AudioTs,
        Event::SourceVolume(TS),
    ];
    want.extend(per_mix(|mix| match mix {
        0 | 2 => vec![Event::ClearMix(mix, 2 * FRAMES)],
        _ => vec![],
    }));
    assert_eq!(m.events(), want);
}

#[test]
fn muted_tick_clear_covers_only_the_ticks_channels() {
    for channels in [1, 2, 6, 8] {
        let m = Model::new(state(0.0, 0b1, vec![]));
        apply_audio_volume(&m, (), 0b1, channels, RATE);
        assert!(
            m.events().contains(&Event::ClearMix(0, FRAMES * channels)),
            "{channels}"
        );
    }
}

#[test]
fn muted_custom_render_clears_every_mix() {
    let mut s = state(0.0, 0b10_0101, vec![]);
    s.muted = true;
    s.custom = true;
    let m = Model::new(s);
    apply_audio_volume(&m, (), 0b00_0111, 2, RATE);
    assert_eq!(m.events().last(), Some(&Event::Clear));
}

#[test]
fn an_action_at_the_ticks_end_is_not_due() {
    let m = Model::new(state(0.5, 1, vec![vol(TS + TICK, 0.25), vol(TS, 2.0)]));
    apply_audio_volume(&m, (), 1, 2, RATE);
    let mut want = vec![
        Event::Lock,
        Event::Count,
        Event::Action(0),
        Event::Unlock,
        Event::AudioTs,
        Event::AudioTs,
        Event::SourceVolume(TS),
    ];
    want.extend(per_mix(|mix| match mix {
        0 => vec![Event::MulBlock(0, 2048, 0.5)],
        _ => vec![],
    }));
    assert_eq!(m.events(), want);
    assert_eq!(m.state.borrow().queue.len(), 2);
}

#[test]
fn the_due_check_wraps_at_the_clocks_end() {
    // audio_ts + duration wraps, so nothing at or after audio_ts is due.
    let mut s = state(1.0, 1, vec![vol(u64::MAX - 1, 0.5)]);
    s.audio_ts = u64::MAX - 10;
    let m = Model::new(s);
    apply_audio_volume(&m, (), 1, 2, RATE);
    assert_eq!(m.state.borrow().queue.len(), 1);
    // and no sample rate makes the tick 0 ns long
    let m = Model::new(state(1.0, 1, vec![vol(TS, 0.5)]));
    apply_audio_volume(&m, (), 1, 2, 0);
    assert_eq!(m.state.borrow().queue.len(), 1);
    let m = Model::new(state(1.0, 1, vec![vol(TS - 1, 0.5)]));
    apply_audio_volume(&m, (), 1, 2, 0);
    assert!(m.state.borrow().queue.is_empty());
}

#[test]
fn a_due_action_applies_at_its_frame() {
    let m = Model::new(state(1.0, 0b10_0001, vec![vol(at(480), 0.5)]));
    apply_audio_volume(&m, (), 0b00_0101, 2, RATE);
    let mut want = vec![
        // apply_audio_volume(): the copy and the due check
        Event::Lock,
        Event::Count,
        Event::Action(0),
        Event::Unlock,
        Event::AudioTs,
        // apply_audio_actions()
        Event::AudioTs,
        Event::SourceVolume(TS),
        Event::Lock,
        Event::Count,
        Event::Action(0),
        Event::AudioTs,
        Event::AudioTs,
        Event::Erase(0),
        Event::SetVolume(0.5),
        Event::SourceVolume(at(480)),
        Event::Count,
        Event::Unlock,
    ];
    // the source's mixes, not the tick's
    want.extend(per_mix(|mix| match mix {
        0 | 5 => vec![Event::MulData(mix, 0), Event::MulData(mix, 1)],
        _ => vec![],
    }));
    assert_eq!(m.events(), want);
    let data = m.vol_data.borrow();
    assert_eq!(data.len(), 4);
    for v in data.iter() {
        assert_eq!(*v, curve(&[(0, 1.0), (480, 0.5)]));
    }
    assert!(m.state.borrow().queue.is_empty());
}

#[test]
fn an_older_action_is_clamped_to_audio_ts() {
    let m = Model::new(state(1.0, 1, vec![vol(TS - 5 * MS, 0.25)]));
    apply_audio_actions(&m, (), 1, RATE);
    let events = m.events();
    assert_eq!(
        events[..10],
        [
            Event::AudioTs,
            Event::SourceVolume(TS),
            Event::Lock,
            Event::Count,
            Event::Action(0),
            // older, the clamp, the frame
            Event::AudioTs,
            Event::AudioTs,
            Event::AudioTs,
            Event::Erase(0),
            Event::SetVolume(0.25),
        ]
    );
    // get_source_volume() at the clamped timestamp
    assert_eq!(events[10], Event::SourceVolume(TS));
    assert_eq!(m.vol_data.borrow()[0], curve(&[(0, 0.25)]));
}

#[test]
fn an_action_past_the_tick_stops_the_loop_and_stays() {
    let late = vol(TS + 30 * MS, 2.0);
    let m = Model::new(state(
        1.0,
        1,
        vec![vol(at(96), 0.5), vol(at(960), 0.25), late],
    ));
    apply_audio_actions(&m, (), 1, RATE);
    let events = m.events();
    let unlock = events.iter().position(|e| *e == Event::Unlock).unwrap();
    assert_eq!(
        events[unlock - 4..=unlock],
        [
            Event::Count,
            Event::Action(0),
            Event::AudioTs,
            Event::AudioTs,
            Event::Unlock
        ]
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, Event::Erase(_)))
            .count(),
        2
    );
    assert_eq!(m.state.borrow().queue, [late]);
    assert_eq!(m.state.borrow().volume, 0.25);
    assert_eq!(
        m.vol_data.borrow()[0],
        curve(&[(0, 1.0), (96, 0.5), (960, 0.25)])
    );
}

#[test]
fn an_action_on_the_last_frame_applies() {
    let m = Model::new(state(1.0, 1, vec![vol(TS, 0.5), vol(TS + TICK, 0.25)]));
    apply_audio_actions(&m, (), 1, RATE);
    assert!(m.state.borrow().queue.is_empty());
    assert_eq!(m.vol_data.borrow()[0], curve(&[(0, 0.5), (1023, 0.25)]));
    // one frame later stops
    let m = Model::new(state(1.0, 1, vec![vol(TS, 0.5), vol(at(1056), 0.25)]));
    apply_audio_actions(&m, (), 1, RATE);
    assert_eq!(m.state.borrow().queue.len(), 1);
    assert_eq!(m.vol_data.borrow()[0], curve(&[(0, 0.5)]));
}

#[test]
fn an_older_action_after_a_later_one_fills_nothing() {
    let m = Model::new(state(1.0, 1, vec![vol(at(480), 0.5), vol(TS - MS, 0.25)]));
    apply_audio_actions(&m, (), 1, RATE);
    assert_eq!(m.vol_data.borrow()[0], curve(&[(0, 1.0), (480, 0.25)]));
    assert!(m.events().contains(&Event::SourceVolume(TS)));
}

#[test]
fn each_action_sets_its_field() {
    let cases = [
        (ActionKind::Volume(0.75), Event::SetVolume(0.75)),
        (ActionKind::Volume(f32::NAN), Event::SetVolume(f32::NAN)),
        (ActionKind::Mute(true), Event::SetMuted(true)),
        (ActionKind::Mute(false), Event::SetMuted(false)),
        (ActionKind::PushToTalk(true), Event::SetPtt(true)),
        (ActionKind::PushToTalk(false), Event::SetPtt(false)),
        (ActionKind::PushToMute(true), Event::SetPtm(true)),
        (ActionKind::PushToMute(false), Event::SetPtm(false)),
    ];
    for (kind, event) in cases {
        let m = Model::new(State::default());
        apply_audio_action(&m, (), &Action { timestamp: 7, kind });
        let events = m.events();
        assert_eq!(events.len(), 1, "{kind:?}");
        match (events[0], event) {
            (Event::SetVolume(a), Event::SetVolume(b)) => assert_eq!(a.to_bits(), b.to_bits()),
            (a, b) => assert_eq!(a, b),
        }
    }
    let m = Model::new(State::default());
    apply_audio_action(
        &m,
        (),
        &Action {
            timestamp: 7,
            kind: ActionKind::Other,
        },
    );
    assert!(m.events().is_empty());
}

#[test]
fn each_applied_action_is_seen_by_the_next_volume() {
    let mute = |timestamp, set| Action {
        timestamp,
        kind: ActionKind::Mute(set),
    };
    let m = Model::new(state(
        1.0,
        0x3f,
        vec![mute(at(96), true), vol(at(480), 0.5), mute(at(960), false)],
    ));
    apply_audio_actions(&m, (), 2, RATE);
    let events = m.events();
    let volumes: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            Event::SourceVolume(t) => Some(*t),
            _ => None,
        })
        .collect();
    assert_eq!(volumes, [TS, at(96), at(480), at(960)]);
    assert_eq!(m.vol_data.borrow().len(), 12);
    assert_eq!(
        m.vol_data.borrow()[0],
        curve(&[(0, 1.0), (96, 0.0), (960, 0.5)])
    );
    let s = m.state.borrow();
    assert!(!s.muted);
    assert_eq!(s.volume, 0.5);
}

#[test]
fn actions_on_no_mix_multiply_nothing() {
    let m = Model::new(state(1.0, 0, vec![vol(at(480), 0.5)]));
    apply_audio_volume(&m, (), 0x3f, 2, RATE);
    let events = m.events();
    assert!(!events.iter().any(|e| matches!(e, Event::MulData(..))));
    assert_eq!(
        events.iter().filter(|e| **e == Event::AudioMixers).count(),
        MAX_AUDIO_MIXES
    );
    assert_eq!(m.state.borrow().volume, 0.5);
}

#[test]
fn an_empty_queue_in_the_actions_step_fills_the_volume() {
    // apply_audio_volume() saw a due action, but the queue is empty when
    // apply_audio_actions() locks again: the whole tick at the volume.
    let m = Model::new(state(0.5, 1, vec![]));
    apply_audio_actions(&m, (), 1, RATE);
    assert_eq!(
        m.events(),
        [
            Event::AudioTs,
            Event::SourceVolume(TS),
            Event::Lock,
            Event::Count,
            Event::Unlock,
            Event::AudioMixers,
            Event::MulData(0, 0),
            Event::AudioMixers,
            Event::AudioMixers,
            Event::AudioMixers,
            Event::AudioMixers,
            Event::AudioMixers,
        ]
    );
    assert_eq!(m.vol_data.borrow()[0], curve(&[(0, 0.5)]));
}
