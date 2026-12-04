//! Tier 1: `obs_source::media_actions` over a recording model of the queue,
//! the callbacks and the signal, mirroring `test_source_media_actions`:
//! every queued action runs in one tick, oldest first, callback then signal
//! (none for set-time); what a callback or a signal handler queues runs in
//! the same tick; a type outside the enum is dropped and a
//! `MEDIA_ACTION_NONE` ends the tick, leaving the rest queued.
use core::ffi::CStr;
use obs_source::media_actions::{Action, Source, process};
use obs_source::media_admission::action;
use proptest::prelude::*;
use std::collections::VecDeque;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Event {
    Pop(Option<Action>),
    PlayPause(bool),
    Restart,
    Stop,
    Next,
    Previous,
    SetTime(i64),
    Signal(&'static CStr),
}

#[derive(Default)]
struct Model {
    queue: VecDeque<Action>,
    events: Vec<Event>,
    /// Queued (once) when the restart callback runs.
    on_restart: Option<Action>,
    /// Queued (once) when `media_restart` is emitted.
    on_restart_signal: Option<Action>,
}

impl Source for Model {
    fn pop(&mut self) -> Option<Action> {
        let action = self.queue.pop_front();
        self.events.push(Event::Pop(action));
        action
    }
    fn play_pause(&mut self, pause: bool) {
        self.events.push(Event::PlayPause(pause));
    }
    fn restart(&mut self) {
        self.events.push(Event::Restart);
        if let Some(action) = self.on_restart.take() {
            self.queue.push_back(action);
        }
    }
    fn stop(&mut self) {
        self.events.push(Event::Stop);
    }
    fn next(&mut self) {
        self.events.push(Event::Next);
    }
    fn previous(&mut self) {
        self.events.push(Event::Previous);
    }
    fn set_time(&mut self, ms: i64) {
        self.events.push(Event::SetTime(ms));
    }
    fn signal(&mut self, signal: &'static CStr) {
        self.events.push(Event::Signal(signal));
        if signal == c"media_restart"
            && let Some(action) = self.on_restart_signal.take()
        {
            self.queue.push_back(action);
        }
    }
}

const fn of(action_type: i32) -> Action {
    Action {
        action_type,
        pause: false,
        ms: 0,
    }
}

const fn play_pause(pause: bool) -> Action {
    Action {
        action_type: action::PLAY_PAUSE,
        pause,
        ms: 0,
    }
}

const fn set_time(ms: i64) -> Action {
    Action {
        action_type: action::SET_TIME,
        pause: false,
        ms,
    }
}

/// The events of one action that was taken off the queue.
fn ran(action: Action) -> Vec<Event> {
    let mut events = vec![Event::Pop(Some(action))];
    match action.action_type {
        action::PLAY_PAUSE => {
            events.push(Event::PlayPause(action.pause));
            events.push(Event::Signal(if action.pause {
                c"media_pause"
            } else {
                c"media_play"
            }));
        }
        action::RESTART => events.extend([Event::Restart, Event::Signal(c"media_restart")]),
        action::STOP => events.extend([Event::Stop, Event::Signal(c"media_stopped")]),
        action::NEXT => events.extend([Event::Next, Event::Signal(c"media_next")]),
        action::PREVIOUS => events.extend([Event::Previous, Event::Signal(c"media_previous")]),
        action::SET_TIME => events.push(Event::SetTime(action.ms)),
        _ => {}
    }
    events
}

fn tick(model: &mut Model) {
    model.events.clear();
    process(model);
}

/// empty_queue_does_nothing: one pop, nothing called or signalled.
#[test]
fn empty_queue_does_nothing() {
    let mut model = Model::default();
    tick(&mut model);
    assert_eq!(model.events, [Event::Pop(None)]);
}

/// each_action_calls_then_signals: oldest first, callback then signal,
/// set-time without a signal; then the empty pop ends the tick.
#[test]
fn each_action_calls_then_signals() {
    let queued = [
        play_pause(true),
        play_pause(false),
        of(action::RESTART),
        of(action::STOP),
        of(action::NEXT),
        of(action::PREVIOUS),
        set_time(123_456_789_012),
        set_time(-5),
    ];
    let mut model = Model {
        queue: queued.into(),
        ..Model::default()
    };
    tick(&mut model);
    let mut expected: Vec<Event> = queued.into_iter().flat_map(ran).collect();
    expected.push(Event::Pop(None));
    assert_eq!(model.events, expected);
    assert!(model.queue.is_empty());
    tick(&mut model);
    assert_eq!(model.events, [Event::Pop(None)]);
}

/// callbacks_may_queue_more: an action queued from a callback or a signal
/// runs in the same tick, after those already queued.
#[test]
fn callbacks_may_queue_more() {
    let mut model = Model {
        queue: [of(action::RESTART), of(action::PREVIOUS)].into(),
        on_restart: Some(of(action::NEXT)),
        on_restart_signal: Some(of(action::STOP)),
        ..Model::default()
    };
    tick(&mut model);
    let mut expected: Vec<Event> = [
        of(action::RESTART),
        of(action::PREVIOUS),
        of(action::NEXT),
        of(action::STOP),
    ]
    .into_iter()
    .flat_map(ran)
    .collect();
    expected.push(Event::Pop(None));
    assert_eq!(model.events, expected);
}

/// unknown_type_skipped_none_stops: out-of-enum types are dropped; a NONE
/// ends the tick and the actions behind it wait for the next.
#[test]
fn unknown_type_skipped_none_stops() {
    let none = of(action::NONE);
    let mut model = Model {
        queue: [
            of(99),
            of(-1),
            of(action::STOP),
            none,
            set_time(42),
            play_pause(true),
        ]
        .into(),
        ..Model::default()
    };
    tick(&mut model);
    let expected: Vec<Event> = [of(99), of(-1), of(action::STOP)]
        .into_iter()
        .flat_map(ran)
        .chain([Event::Pop(Some(none))])
        .collect();
    assert_eq!(model.events, expected);
    assert_eq!(model.queue, [set_time(42), play_pause(true)]);
    tick(&mut model);
    let mut expected: Vec<Event> = [set_time(42), play_pause(true)]
        .into_iter()
        .flat_map(ran)
        .collect();
    expected.push(Event::Pop(None));
    assert_eq!(model.events, expected);
}

/// The pause of an action other than play/pause is never read: a set-time
/// whose model carries `pause` still signals nothing.
#[test]
fn pause_read_only_for_play_pause() {
    let mut model = Model {
        queue: [Action {
            action_type: action::SET_TIME,
            pause: true,
            ms: 9,
        }]
        .into(),
        ..Model::default()
    };
    tick(&mut model);
    assert_eq!(
        model.events,
        [
            Event::Pop(Some(Action {
                action_type: action::SET_TIME,
                pause: true,
                ms: 9
            })),
            Event::SetTime(9),
            Event::Pop(None)
        ]
    );
}

fn any_action() -> impl Strategy<Value = Action> {
    (-2i32..9, any::<bool>(), any::<i64>()).prop_map(|(action_type, pause, ms)| Action {
        action_type,
        pause: action_type == action::PLAY_PAUSE && pause,
        ms: if action_type == action::SET_TIME {
            ms
        } else {
            0
        },
    })
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]
    /// Any queue: the tick runs every action up to the first NONE (taken
    /// off too), and leaves the rest.
    #[test]
    fn any_queue(queue in proptest::collection::vec(any_action(), 0..12)) {
        let mut model = Model { queue: queue.clone().into(), ..Model::default() };
        tick(&mut model);
        let stop = queue.iter().position(|a| a.action_type == action::NONE);
        let run = stop.unwrap_or(queue.len());
        let mut expected: Vec<Event> = queue.iter().take(run).copied().flat_map(ran).collect();
        match stop {
            Some(at) => expected.push(Event::Pop(queue.get(at).copied())),
            None => expected.push(Event::Pop(None)),
        }
        prop_assert_eq!(&model.events, &expected);
        let left: Vec<Action> = queue.iter().skip(run.saturating_add(1)).copied().collect();
        prop_assert_eq!(model.queue.iter().copied().collect::<Vec<_>>(), left);
    }
}
