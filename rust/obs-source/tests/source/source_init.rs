//! Tier 1: `obs_source_init()` over a recording model of the field stores,
//! the mutexes, the reads, the allocations and the calls, without FFI or
//! unsafe code.
use obs_source::source_init::{
    ALL_MIXERS, AUDIO_OUTPUT_FRAMES, MAX_AUDIO_CHANNELS, MAX_AUDIO_MIXES, MIX_BUFFER_SIZE, Mutex,
    OBS_SOURCE_AUDIO, OBS_SOURCE_COMPOSITE, OBS_SOURCE_TYPE_TRANSITION, OUTPUT_BUFFER_SIZE,
    SourceInit, init,
};

#[derive(Clone, Debug, PartialEq)]
enum Event {
    UserVolume(f32),
    Volume(f32),
    SyncOffset(i64),
    Balance(f32),
    AudioActive(bool),
    InitValue(Mutex),
    Init(Mutex),
    InitRecursive(Mutex),
    OutputFlags,
    AudioMix,
    Type,
    /// An allocation (counted from 0) of this many bytes.
    Alloc(usize, usize),
    /// `audio_output_buf[mix][ch]` = allocation + offset in floats.
    OutputBuf(usize, usize, usize, usize),
    /// `audio_mix_buf[ch]` = allocation + offset in floats.
    MixBuf(usize, usize, usize),
    TransitionInit,
    InitControl,
    TopFirst(bool),
    Mixers(u32),
    PrivateSettings,
}

/// A model source: its `info`, which mutex init (counted from 0) fails,
/// whether `obs_transition_init()` fails, a change of `info` made by the
/// n-th event, and every event in order.
#[derive(Default)]
struct Model {
    flags: u32,
    audio_mix: bool,
    source_type: i32,
    fail_mutex: Option<usize>,
    fail_transition: bool,
    change: Option<(usize, u32, bool, i32)>,
    mutex_inits: usize,
    allocs: usize,
    events: Vec<Event>,
}

impl Model {
    fn new(flags: u32, audio_mix: bool, source_type: i32) -> Self {
        Self {
            flags,
            audio_mix,
            source_type,
            ..Self::default()
        }
    }

    fn push(&mut self, event: Event) {
        self.events.push(event);
        if let Some((at, flags, audio_mix, source_type)) = self.change
            && at + 1 == self.events.len()
        {
            self.flags = flags;
            self.audio_mix = audio_mix;
            self.source_type = source_type;
        }
    }

    fn mutex(&mut self, event: Event) -> bool {
        self.push(event);
        let index = self.mutex_inits;
        self.mutex_inits += 1;
        self.fail_mutex != Some(index)
    }
}

impl SourceInit for Model {
    type Buffer = usize;
    fn set_user_volume(&mut self, volume: f32) {
        self.push(Event::UserVolume(volume));
    }
    fn set_volume(&mut self, volume: f32) {
        self.push(Event::Volume(volume));
    }
    fn set_sync_offset(&mut self, offset: i64) {
        self.push(Event::SyncOffset(offset));
    }
    fn set_balance(&mut self, balance: f32) {
        self.push(Event::Balance(balance));
    }
    fn set_audio_active(&mut self, active: bool) {
        self.push(Event::AudioActive(active));
    }
    fn mutex_init_value(&mut self, mutex: Mutex) {
        self.push(Event::InitValue(mutex));
    }
    fn mutex_init(&mut self, mutex: Mutex) -> bool {
        self.mutex(Event::Init(mutex))
    }
    fn mutex_init_recursive(&mut self, mutex: Mutex) -> bool {
        self.mutex(Event::InitRecursive(mutex))
    }
    fn output_flags(&mut self) -> u32 {
        let flags = self.flags;
        self.push(Event::OutputFlags);
        flags
    }
    fn has_audio_mix(&mut self) -> bool {
        let audio_mix = self.audio_mix;
        self.push(Event::AudioMix);
        audio_mix
    }
    fn source_type(&mut self) -> i32 {
        let source_type = self.source_type;
        self.push(Event::Type);
        source_type
    }
    fn alloc_zeroed(&mut self, size: usize) -> usize {
        let index = self.allocs;
        self.allocs += 1;
        self.push(Event::Alloc(index, size));
        index
    }
    fn set_output_buf(&mut self, mix: usize, ch: usize, buffer: usize, offset: usize) {
        self.push(Event::OutputBuf(mix, ch, buffer, offset));
    }
    fn set_mix_buf(&mut self, ch: usize, buffer: usize, offset: usize) {
        self.push(Event::MixBuf(ch, buffer, offset));
    }
    fn transition_init(&mut self) -> bool {
        self.push(Event::TransitionInit);
        !self.fail_transition
    }
    fn init_control(&mut self) {
        self.push(Event::InitControl);
    }
    fn set_deinterlace_top_first(&mut self, top_first: bool) {
        self.push(Event::TopFirst(top_first));
    }
    fn set_audio_mixers(&mut self, mixers: u32) {
        self.push(Event::Mixers(mixers));
    }
    fn create_private_settings(&mut self) {
        self.push(Event::PrivateSettings);
    }
}

/// The defaults, the init values and the eight inits, in the C's order.
fn head() -> Vec<Event> {
    let mut events = vec![
        Event::UserVolume(1.0),
        Event::Volume(1.0),
        Event::SyncOffset(0),
        Event::Balance(0.5),
        Event::AudioActive(true),
    ];
    events.extend(
        [
            Mutex::Filter,
            Mutex::Async,
            Mutex::Audio,
            Mutex::AudioBuf,
            Mutex::AudioCb,
            Mutex::CaptionCb,
            Mutex::MediaActions,
            Mutex::Settings,
        ]
        .map(Event::InitValue),
    );
    events.extend(inits());
    events
}

fn inits() -> [Event; 9] {
    [
        Event::InitRecursive(Mutex::Filter),
        Event::Init(Mutex::AudioBuf),
        Event::Init(Mutex::AudioActions),
        Event::Init(Mutex::AudioCb),
        Event::Init(Mutex::Audio),
        Event::InitRecursive(Mutex::Async),
        Event::Init(Mutex::CaptionCb),
        Event::Init(Mutex::MediaActions),
        Event::Init(Mutex::Settings),
    ]
}

/// The control, the field order, the mixers and the private settings.
fn tail() -> [Event; 4] {
    [
        Event::InitControl,
        Event::TopFirst(true),
        Event::Mixers(ALL_MIXERS),
        Event::PrivateSettings,
    ]
}

/// The output buffer from allocation `buffer`: the allocation, then every
/// mix's channels in order.
fn output_buffer(buffer: usize) -> Vec<Event> {
    let mut events = vec![Event::Alloc(buffer, OUTPUT_BUFFER_SIZE)];
    for mix in 0..MAX_AUDIO_MIXES {
        for ch in 0..MAX_AUDIO_CHANNELS {
            events.push(Event::OutputBuf(
                mix,
                ch,
                buffer,
                mix * AUDIO_OUTPUT_FRAMES * MAX_AUDIO_CHANNELS + AUDIO_OUTPUT_FRAMES * ch,
            ));
        }
    }
    events
}

fn mix_buffer(buffer: usize) -> Vec<Event> {
    let mut events = vec![Event::Alloc(buffer, MIX_BUFFER_SIZE)];
    for ch in 0..MAX_AUDIO_CHANNELS {
        events.push(Event::MixBuf(ch, buffer, AUDIO_OUTPUT_FRAMES * ch));
    }
    events
}

fn run(model: &mut Model) -> bool {
    init(model)
}

#[test]
fn a_plain_input_gets_the_defaults_in_order() {
    let mut model = Model::new(0, false, 0);
    assert!(run(&mut model));
    let mut want = head();
    // Not audio: the flags are read again for the composite test.
    want.extend([
        Event::OutputFlags,
        Event::OutputFlags,
        Event::AudioMix,
        Event::Type,
    ]);
    want.extend(tail());
    assert_eq!(model.events, want);
}

#[test]
fn an_audio_source_gets_the_output_buffer() {
    let mut model = Model::new(OBS_SOURCE_AUDIO, false, 0);
    assert!(run(&mut model));
    let mut want = head();
    // Audio: the composite test is never made.
    want.push(Event::OutputFlags);
    want.extend(output_buffer(0));
    want.extend([Event::AudioMix, Event::Type]);
    want.extend(tail());
    assert_eq!(model.events, want);
}

#[test]
fn a_composite_source_gets_the_output_buffer() {
    let mut model = Model::new(OBS_SOURCE_COMPOSITE, false, 0);
    assert!(run(&mut model));
    let mut want = head();
    want.extend([Event::OutputFlags, Event::OutputFlags]);
    want.extend(output_buffer(0));
    want.extend([Event::AudioMix, Event::Type]);
    want.extend(tail());
    assert_eq!(model.events, want);
}

#[test]
fn the_output_buffer_is_one_allocation_of_every_mix_in_a_row() {
    assert_eq!(OUTPUT_BUFFER_SIZE, 4 * 1024 * 8 * 6);
    let events = output_buffer(0);
    let offsets: Vec<usize> = events
        .iter()
        .filter_map(|e| match e {
            Event::OutputBuf(_, _, _, offset) => Some(*offset),
            _ => None,
        })
        .collect();
    // Every channel of every mix, 1024 floats apart, none overlapping.
    assert_eq!(offsets, (0..48).map(|i| i * 1024).collect::<Vec<_>>());
}

#[test]
fn an_audio_mix_source_gets_the_mix_buffer() {
    let mut model = Model::new(0, true, 0);
    assert!(run(&mut model));
    let mut want = head();
    want.extend([Event::OutputFlags, Event::OutputFlags, Event::AudioMix]);
    want.extend(mix_buffer(0));
    want.push(Event::Type);
    want.extend(tail());
    assert_eq!(model.events, want);
    assert_eq!(MIX_BUFFER_SIZE, 4 * 1024 * 8);
}

#[test]
fn both_buffers_output_first() {
    let mut model = Model::new(OBS_SOURCE_AUDIO | OBS_SOURCE_COMPOSITE, true, 0);
    assert!(run(&mut model));
    let mut want = head();
    want.push(Event::OutputFlags);
    want.extend(output_buffer(0));
    want.push(Event::AudioMix);
    want.extend(mix_buffer(1));
    want.push(Event::Type);
    want.extend(tail());
    assert_eq!(model.events, want);
}

#[test]
fn a_transition_is_initialized_after_the_buffers() {
    let mut model = Model::new(OBS_SOURCE_COMPOSITE, false, OBS_SOURCE_TYPE_TRANSITION);
    assert!(run(&mut model));
    let mut want = head();
    want.extend([Event::OutputFlags, Event::OutputFlags]);
    want.extend(output_buffer(0));
    want.extend([Event::AudioMix, Event::Type, Event::TransitionInit]);
    want.extend(tail());
    assert_eq!(model.events, want);
}

#[test]
fn a_failed_transition_init_ends_it() {
    let mut model = Model::new(0, true, OBS_SOURCE_TYPE_TRANSITION);
    model.fail_transition = true;
    assert!(!run(&mut model));
    let mut want = head();
    want.extend([Event::OutputFlags, Event::OutputFlags, Event::AudioMix]);
    want.extend(mix_buffer(0));
    want.extend([Event::Type, Event::TransitionInit]);
    assert_eq!(model.events, want);
}

#[test]
fn only_a_transition_runs_the_transition_init() {
    for source_type in [-1, 0, 1, 3, 4, 99, i32::MIN, i32::MAX] {
        let mut model = Model::new(0, false, source_type);
        model.fail_transition = true;
        assert!(run(&mut model), "type {source_type}");
        assert!(!model.events.contains(&Event::TransitionInit));
    }
}

#[test]
fn a_failed_mutex_init_ends_it_there() {
    for fail in 0..9 {
        let mut model = Model::new(OBS_SOURCE_AUDIO, true, OBS_SOURCE_TYPE_TRANSITION);
        model.fail_mutex = Some(fail);
        assert!(!run(&mut model), "mutex {fail}");
        let want: Vec<Event> = head().into_iter().take(5 + 8 + fail + 1).collect();
        assert_eq!(model.events, want, "mutex {fail}");
    }
}

#[test]
fn audio_actions_mutex_gets_no_init_value() {
    let mut model = Model::new(0, false, 0);
    run(&mut model);
    assert!(
        !model
            .events
            .contains(&Event::InitValue(Mutex::AudioActions))
    );
    assert!(model.events.contains(&Event::Init(Mutex::AudioActions)));
}

#[test]
fn filter_and_async_are_the_recursive_mutexes() {
    let mut model = Model::new(0, false, 0);
    run(&mut model);
    let recursive: Vec<Mutex> = model
        .events
        .iter()
        .filter_map(|e| match e {
            Event::InitRecursive(m) => Some(*m),
            _ => None,
        })
        .collect();
    assert_eq!(recursive, [Mutex::Filter, Mutex::Async]);
}

#[test]
fn the_info_is_read_after_the_mutexes() {
    // The last mutex init (event 19) makes the source audio, with a mix
    // and a transition: the init sees the new info.
    let mut model = Model::new(0, false, 0);
    model.change = Some((19, OBS_SOURCE_AUDIO, true, OBS_SOURCE_TYPE_TRANSITION));
    assert!(run(&mut model));
    let mut want = head();
    want.push(Event::OutputFlags);
    want.extend(output_buffer(0));
    want.push(Event::AudioMix);
    want.extend(mix_buffer(1));
    want.extend([Event::Type, Event::TransitionInit]);
    want.extend(tail());
    assert_eq!(model.events, want);
}

#[test]
fn audio_mix_and_type_are_read_after_the_output_buffer() {
    // The output buffer's allocation (event 21) adds a mix and makes it a
    // transition.
    let mut model = Model::new(OBS_SOURCE_AUDIO, false, 0);
    model.change = Some((21, OBS_SOURCE_AUDIO, true, OBS_SOURCE_TYPE_TRANSITION));
    assert!(run(&mut model));
    assert!(model.events.contains(&Event::Alloc(1, MIX_BUFFER_SIZE)));
    assert!(model.events.contains(&Event::TransitionInit));
    // The mix buffer's allocation takes the transition away again.
    let mut model = Model::new(0, true, OBS_SOURCE_TYPE_TRANSITION);
    model.change = Some((23, 0, true, 0));
    assert!(run(&mut model));
    assert!(!model.events.contains(&Event::TransitionInit));
}

#[test]
fn every_flag_set_mix_and_type_succeeds_with_the_same_tail() {
    let bits = [
        0u32,
        1,
        OBS_SOURCE_AUDIO,
        4,
        OBS_SOURCE_COMPOSITE,
        0x8000_0000,
    ];
    for mask in 0u32..(1 << bits.len()) {
        let flags = bits
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .fold(0, |acc, (_, b)| acc | b);
        for audio_mix in [false, true] {
            for source_type in 0..4 {
                let mut model = Model::new(flags, audio_mix, source_type);
                assert!(run(&mut model));
                let output = flags & (OBS_SOURCE_AUDIO | OBS_SOURCE_COMPOSITE) != 0;
                let allocs: Vec<usize> = model
                    .events
                    .iter()
                    .filter_map(|e| match e {
                        Event::Alloc(_, size) => Some(*size),
                        _ => None,
                    })
                    .collect();
                let mut want = Vec::new();
                if output {
                    want.push(OUTPUT_BUFFER_SIZE);
                }
                if audio_mix {
                    want.push(MIX_BUFFER_SIZE);
                }
                assert_eq!(allocs, want, "{flags:#x} {audio_mix} {source_type}");
                assert_eq!(
                    model
                        .events
                        .iter()
                        .filter(|e| **e == Event::TransitionInit)
                        .count(),
                    usize::from(source_type == OBS_SOURCE_TYPE_TRANSITION)
                );
                assert!(model.events.ends_with(&tail()));
            }
        }
    }
}
