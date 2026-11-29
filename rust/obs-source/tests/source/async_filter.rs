//! Tier 1: `obs_source::async_filter` over a recording model of the
//! source's filter list, the filters' fields and callbacks and
//! `filter_mutex`, mirroring the `test_source_async_filter` cases one
//! access at a time: the walk from the last filter in the array to the
//! first, the skip of a disabled filter, of one without data (its callback
//! not looked at) and of one without the callback, a NULL that stops the
//! walk, a replacement passed on, the count read once and each entry once,
//! and `filter_mutex` held around the video walk and never taken by the
//! audio walk.
use obs_source::async_filter::{Host, filter_async_audio, filter_async_video};
use std::cell::RefCell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Lock,
    Unlock,
    Count,
    Filter(usize),
    Enabled(char),
    HasData(char),
    HasVideo(char),
    HasAudio(char),
    Video(char, Option<u32>),
    Audio(char, Option<u32>),
}

/// What a filter's callback returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ret {
    /// What it got.
    Same,
    /// NULL.
    Null,
    /// Another frame or packet.
    Other(u32),
}

#[derive(Debug, Clone, Copy)]
struct Spec {
    name: char,
    enabled: bool,
    data: bool,
    video: bool,
    audio: bool,
    ret: Ret,
    /// The callback inserts this filter at index 0, as
    /// `obs_source_filter_add()` does.
    inserts: Option<char>,
}

fn filter(name: char) -> Spec {
    Spec {
        name,
        enabled: true,
        data: true,
        video: true,
        audio: true,
        ret: Ret::Same,
        inserts: None,
    }
}

struct Model {
    /// `filters.array`, in array order.
    filters: RefCell<Vec<Spec>>,
    events: RefCell<Vec<Event>>,
    locked: RefCell<bool>,
    /// The audio walk's callers hold the mutex.
    caller_holds: bool,
}

impl Model {
    /// A source with these filters, given in the order they were added
    /// (each `obs_source_filter_add()` inserts at 0).
    fn new(added: &[Spec]) -> Self {
        Model {
            filters: RefCell::new(added.iter().rev().copied().collect()),
            events: RefCell::new(Vec::new()),
            locked: RefCell::new(false),
            caller_holds: false,
        }
    }
    fn holding(mut self) -> Self {
        self.caller_holds = true;
        *self.locked.borrow_mut() = true;
        self
    }
    fn push(&self, event: Event) {
        self.events.borrow_mut().push(event);
    }
    fn events(&self) -> Vec<Event> {
        std::mem::take(&mut self.events.borrow_mut())
    }
    fn spec(&self, id: usize) -> Spec {
        self.filters.borrow()[id]
    }
    fn locked(&self) -> bool {
        *self.locked.borrow()
    }
    fn call(&self, id: usize, input: Option<u32>) -> Option<u32> {
        assert!(self.locked(), "a callback without filter_mutex");
        let spec = self.spec(id);
        assert!(spec.data, "a callback without data");
        if let Some(name) = spec.inserts {
            self.filters.borrow_mut().insert(0, filter(name));
        }
        match spec.ret {
            Ret::Same => input,
            Ret::Null => None,
            Ret::Other(token) => Some(token),
        }
    }
}

/// Filters are named by their entry: the entry's position never changes in
/// these tests unless a callback inserts, and then the id is the entry the
/// core read.
impl Host for Model {
    type Source = ();
    type Filter = usize;
    type Frame = u32;
    type Audio = u32;
    fn lock_filters(&self, (): ()) {
        assert!(!self.caller_holds, "the audio walk locks");
        assert!(!self.locked(), "locked twice");
        *self.locked.borrow_mut() = true;
        self.push(Event::Lock);
    }
    fn unlock_filters(&self, (): ()) {
        assert!(!self.caller_holds, "the audio walk unlocks");
        assert!(self.locked(), "unlocked while not held");
        *self.locked.borrow_mut() = false;
        self.push(Event::Unlock);
    }
    fn filter_count(&self, (): ()) -> usize {
        assert!(self.locked(), "the list read without filter_mutex");
        self.push(Event::Count);
        self.filters.borrow().len()
    }
    fn filter(&self, (): (), index: usize) -> usize {
        assert!(self.locked(), "the list read without filter_mutex");
        self.push(Event::Filter(index));
        index
    }
    fn enabled(&self, id: usize) -> bool {
        let spec = self.spec(id);
        self.push(Event::Enabled(spec.name));
        spec.enabled
    }
    fn has_data(&self, id: usize) -> bool {
        let spec = self.spec(id);
        self.push(Event::HasData(spec.name));
        spec.data
    }
    fn has_filter_video(&self, id: usize) -> bool {
        let spec = self.spec(id);
        self.push(Event::HasVideo(spec.name));
        spec.video
    }
    fn has_filter_audio(&self, id: usize) -> bool {
        let spec = self.spec(id);
        self.push(Event::HasAudio(spec.name));
        spec.audio
    }
    fn filter_video(&self, id: usize, frame: Option<u32>) -> Option<u32> {
        self.push(Event::Video(self.spec(id).name, frame));
        self.call(id, frame)
    }
    fn filter_audio(&self, id: usize, audio: Option<u32>) -> Option<u32> {
        self.push(Event::Audio(self.spec(id).name, audio));
        self.call(id, audio)
    }
}

/// The accesses of one filter that runs its video callback with `input`.
fn video_call(index: usize, name: char, input: Option<u32>) -> [Event; 5] {
    [
        Event::Filter(index),
        Event::Enabled(name),
        Event::HasData(name),
        Event::HasVideo(name),
        Event::Video(name, input),
    ]
}

fn audio_call(index: usize, name: char, input: Option<u32>) -> [Event; 5] {
    [
        Event::Filter(index),
        Event::Enabled(name),
        Event::HasData(name),
        Event::HasAudio(name),
        Event::Audio(name, input),
    ]
}

fn seq(parts: &[&[Event]]) -> Vec<Event> {
    parts.concat()
}

// ---------------------------------------------------------------- video

#[test]
fn video_without_filters_locks_counts_and_unlocks() {
    let m = Model::new(&[]);
    assert_eq!(filter_async_video(&m, (), Some(7)), Some(7));
    assert_eq!(m.events(), [Event::Lock, Event::Count, Event::Unlock]);
}

#[test]
fn video_runs_the_first_added_first_under_the_mutex() {
    let m = Model::new(&[filter('A'), filter('B'), filter('C')]);
    assert_eq!(filter_async_video(&m, (), Some(7)), Some(7));
    assert_eq!(
        m.events(),
        seq(&[
            &[Event::Lock, Event::Count],
            &video_call(2, 'A', Some(7)),
            &video_call(1, 'B', Some(7)),
            &video_call(0, 'C', Some(7)),
            &[Event::Unlock],
        ])
    );
    assert!(!m.locked());
}

#[test]
fn video_skips_a_disabled_filter_without_reading_more() {
    let b = Spec {
        enabled: false,
        ..filter('B')
    };
    let m = Model::new(&[filter('A'), b, filter('C')]);
    assert_eq!(filter_async_video(&m, (), Some(7)), Some(7));
    assert_eq!(
        m.events(),
        seq(&[
            &[Event::Lock, Event::Count],
            &video_call(2, 'A', Some(7)),
            &[Event::Filter(1), Event::Enabled('B')],
            &video_call(0, 'C', Some(7)),
            &[Event::Unlock],
        ])
    );
}

#[test]
fn video_with_every_filter_disabled_calls_none() {
    let off = |name| Spec {
        enabled: false,
        ..filter(name)
    };
    let m = Model::new(&[off('A'), off('B')]);
    assert_eq!(filter_async_video(&m, (), Some(7)), Some(7));
    assert_eq!(
        m.events(),
        [
            Event::Lock,
            Event::Count,
            Event::Filter(1),
            Event::Enabled('A'),
            Event::Filter(0),
            Event::Enabled('B'),
            Event::Unlock,
        ]
    );
}

#[test]
fn video_without_data_does_not_look_at_the_callback() {
    let x = Spec {
        data: false,
        ..filter('x')
    };
    let m = Model::new(&[x, filter('D')]);
    assert_eq!(filter_async_video(&m, (), Some(7)), Some(7));
    assert_eq!(
        m.events(),
        seq(&[
            &[Event::Lock, Event::Count],
            &[Event::Filter(1), Event::Enabled('x'), Event::HasData('x')],
            &video_call(0, 'D', Some(7)),
            &[Event::Unlock],
        ])
    );
}

#[test]
fn video_skips_a_filter_without_the_callback() {
    let x = Spec {
        video: false,
        ..filter('x')
    };
    let m = Model::new(&[filter('A'), x, filter('D')]);
    assert_eq!(filter_async_video(&m, (), Some(7)), Some(7));
    assert_eq!(
        m.events(),
        seq(&[
            &[Event::Lock, Event::Count],
            &video_call(2, 'A', Some(7)),
            &[
                Event::Filter(1),
                Event::Enabled('x'),
                Event::HasData('x'),
                Event::HasVideo('x'),
            ],
            &video_call(0, 'D', Some(7)),
            &[Event::Unlock],
        ])
    );
}

#[test]
fn video_ignores_the_audio_callback() {
    let x = Spec {
        video: false,
        audio: true,
        ..filter('x')
    };
    let m = Model::new(&[x]);
    assert_eq!(filter_async_video(&m, (), Some(7)), Some(7));
    assert!(!m.events().iter().any(|e| matches!(e, Event::Audio(..))));
}

#[test]
fn video_stops_at_null_and_unlocks() {
    let b = Spec {
        ret: Ret::Null,
        ..filter('B')
    };
    let m = Model::new(&[filter('A'), b, filter('C')]);
    assert_eq!(filter_async_video(&m, (), Some(7)), None);
    assert_eq!(
        m.events(),
        seq(&[
            &[Event::Lock, Event::Count],
            &video_call(2, 'A', Some(7)),
            &video_call(1, 'B', Some(7)),
            &[Event::Unlock],
        ])
    );
    assert!(!m.locked());
}

#[test]
fn video_stops_at_null_from_the_first() {
    let a = Spec {
        ret: Ret::Null,
        ..filter('A')
    };
    let m = Model::new(&[a, filter('B')]);
    assert_eq!(filter_async_video(&m, (), Some(7)), None);
    assert_eq!(
        m.events(),
        seq(&[
            &[Event::Lock, Event::Count],
            &video_call(1, 'A', Some(7)),
            &[Event::Unlock],
        ])
    );
}

#[test]
fn video_null_from_the_last_is_the_result() {
    let b = Spec {
        ret: Ret::Null,
        ..filter('B')
    };
    let m = Model::new(&[filter('A'), b]);
    assert_eq!(filter_async_video(&m, (), Some(7)), None);
    assert_eq!(
        m.events(),
        seq(&[
            &[Event::Lock, Event::Count],
            &video_call(1, 'A', Some(7)),
            &video_call(0, 'B', Some(7)),
            &[Event::Unlock],
        ])
    );
}

#[test]
fn video_passes_a_replacement_on() {
    let a = Spec {
        ret: Ret::Other(9),
        ..filter('A')
    };
    let m = Model::new(&[a, filter('B'), filter('C')]);
    assert_eq!(filter_async_video(&m, (), Some(7)), Some(9));
    assert_eq!(
        m.events(),
        seq(&[
            &[Event::Lock, Event::Count],
            &video_call(2, 'A', Some(7)),
            &video_call(1, 'B', Some(9)),
            &video_call(0, 'C', Some(9)),
            &[Event::Unlock],
        ])
    );
}

#[test]
fn video_null_input_goes_to_the_first_callback_and_stops() {
    let m = Model::new(&[filter('A'), filter('B')]);
    assert_eq!(filter_async_video(&m, (), None), None);
    assert_eq!(
        m.events(),
        seq(&[
            &[Event::Lock, Event::Count],
            &video_call(1, 'A', None),
            &[Event::Unlock],
        ])
    );
}

#[test]
fn video_null_input_without_callbacks_is_the_result() {
    let off = Spec {
        enabled: false,
        ..filter('A')
    };
    let m = Model::new(&[off]);
    assert_eq!(filter_async_video(&m, (), None), None);
}

/// `filters.num` is read once and each entry when its turn comes: a filter
/// added from a callback (at index 0) shifts the entries not yet read.
#[test]
fn video_reads_the_count_once_and_each_entry_in_turn() {
    let a = Spec {
        inserts: Some('D'),
        ..filter('A')
    };
    let m = Model::new(&[a, filter('B'), filter('C')]);
    assert_eq!(filter_async_video(&m, (), Some(7)), Some(7));
    // [C, B, A] becomes [D, C, B, A] during A: index 1 is now C, 0 is D.
    assert_eq!(
        m.events(),
        seq(&[
            &[Event::Lock, Event::Count],
            &video_call(2, 'A', Some(7)),
            &video_call(1, 'C', Some(7)),
            &video_call(0, 'D', Some(7)),
            &[Event::Unlock],
        ])
    );
}

// ---------------------------------------------------------------- audio

#[test]
fn audio_without_filters_takes_no_lock() {
    let m = Model::new(&[]).holding();
    assert_eq!(filter_async_audio(&m, (), Some(7)), Some(7));
    assert_eq!(m.events(), [Event::Count]);
    assert!(m.locked(), "the caller still holds it");
}

#[test]
fn audio_runs_the_first_added_first() {
    let m = Model::new(&[filter('A'), filter('B'), filter('C')]).holding();
    assert_eq!(filter_async_audio(&m, (), Some(7)), Some(7));
    assert_eq!(
        m.events(),
        seq(&[
            &[Event::Count],
            &audio_call(2, 'A', Some(7)),
            &audio_call(1, 'B', Some(7)),
            &audio_call(0, 'C', Some(7)),
        ])
    );
}

#[test]
fn audio_skips_a_disabled_filter_without_reading_more() {
    let b = Spec {
        enabled: false,
        ..filter('B')
    };
    let m = Model::new(&[filter('A'), b, filter('C')]).holding();
    assert_eq!(filter_async_audio(&m, (), Some(7)), Some(7));
    assert_eq!(
        m.events(),
        seq(&[
            &[Event::Count],
            &audio_call(2, 'A', Some(7)),
            &[Event::Filter(1), Event::Enabled('B')],
            &audio_call(0, 'C', Some(7)),
        ])
    );
}

#[test]
fn audio_without_data_does_not_look_at_the_callback() {
    let x = Spec {
        data: false,
        ..filter('x')
    };
    let m = Model::new(&[x, filter('D')]).holding();
    assert_eq!(filter_async_audio(&m, (), Some(7)), Some(7));
    assert_eq!(
        m.events(),
        seq(&[
            &[Event::Count],
            &[Event::Filter(1), Event::Enabled('x'), Event::HasData('x')],
            &audio_call(0, 'D', Some(7)),
        ])
    );
}

#[test]
fn audio_skips_a_filter_without_the_callback() {
    let x = Spec {
        audio: false,
        video: true,
        ..filter('x')
    };
    let m = Model::new(&[x, filter('D')]).holding();
    assert_eq!(filter_async_audio(&m, (), Some(7)), Some(7));
    assert_eq!(
        m.events(),
        seq(&[
            &[Event::Count],
            &[
                Event::Filter(1),
                Event::Enabled('x'),
                Event::HasData('x'),
                Event::HasAudio('x'),
            ],
            &audio_call(0, 'D', Some(7)),
        ])
    );
}

#[test]
fn audio_returns_null_at_once() {
    let b = Spec {
        ret: Ret::Null,
        ..filter('B')
    };
    let m = Model::new(&[filter('A'), b, filter('C')]).holding();
    assert_eq!(filter_async_audio(&m, (), Some(7)), None);
    assert_eq!(
        m.events(),
        seq(&[
            &[Event::Count],
            &audio_call(2, 'A', Some(7)),
            &audio_call(1, 'B', Some(7)),
        ])
    );
}

#[test]
fn audio_null_from_the_last_is_the_result() {
    let b = Spec {
        ret: Ret::Null,
        ..filter('B')
    };
    let m = Model::new(&[filter('A'), b]).holding();
    assert_eq!(filter_async_audio(&m, (), Some(7)), None);
    assert_eq!(
        m.events(),
        seq(&[
            &[Event::Count],
            &audio_call(1, 'A', Some(7)),
            &audio_call(0, 'B', Some(7)),
        ])
    );
}

#[test]
fn audio_passes_a_replacement_on() {
    let b = Spec {
        ret: Ret::Other(9),
        ..filter('B')
    };
    let m = Model::new(&[filter('A'), b, filter('C')]).holding();
    assert_eq!(filter_async_audio(&m, (), Some(7)), Some(9));
    assert_eq!(
        m.events(),
        seq(&[
            &[Event::Count],
            &audio_call(2, 'A', Some(7)),
            &audio_call(1, 'B', Some(7)),
            &audio_call(0, 'C', Some(9)),
        ])
    );
}

#[test]
fn audio_null_input_goes_to_the_first_callback_and_returns() {
    let m = Model::new(&[filter('A'), filter('B')]).holding();
    assert_eq!(filter_async_audio(&m, (), None), None);
    assert_eq!(
        m.events(),
        seq(&[&[Event::Count], &audio_call(1, 'A', None)])
    );
}

#[test]
fn audio_reads_the_count_once_and_each_entry_in_turn() {
    let a = Spec {
        inserts: Some('D'),
        ..filter('A')
    };
    let m = Model::new(&[a, filter('B'), filter('C')]).holding();
    assert_eq!(filter_async_audio(&m, (), Some(7)), Some(7));
    assert_eq!(
        m.events(),
        seq(&[
            &[Event::Count],
            &audio_call(2, 'A', Some(7)),
            &audio_call(1, 'C', Some(7)),
            &audio_call(0, 'D', Some(7)),
        ])
    );
}

#[test]
fn audio_ignores_the_video_callback() {
    let x = Spec {
        video: true,
        audio: false,
        ..filter('x')
    };
    let m = Model::new(&[x]).holding();
    assert_eq!(filter_async_audio(&m, (), Some(7)), Some(7));
    assert!(!m.events().iter().any(|e| matches!(e, Event::Video(..))));
}
