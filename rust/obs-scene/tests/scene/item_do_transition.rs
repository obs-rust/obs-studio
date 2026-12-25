//! Tier 1 mirrors test_sceneitem_do_transition.c through the safe core. The
//! model is one item (its source, show and hide transitions and durations),
//! its scene's active children and the transitions' state (running, slots,
//! size, alignment, scale, duration, connected `"transition_stop"`
//! handlers) and the references the core holds; the real transitions and
//! signals stay Tier 2 and Tier 3 (`test_sceneitem_transition_ref`, #7783).
use obs_scene::item_do_transition::{DEFAULT_DURATION_MS, Transition, do_transition};
use std::cell::RefCell;
use std::collections::BTreeMap;

/// Model sources: 0 is NULL.
const NULL: u32 = 0;
const SCENE: u32 = 1;
const INPUT: u32 = 2;
const SHOW: u32 = 3;
const HIDE: u32 = 4;
const OTHER: u32 = 5;

const INPUT_CX: u32 = 32;
const INPUT_CY: u32 = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Slot(bool),
    Release(u32),
    Running(u32),
    ForceStop(u32),
    Clear(u32),
    Transition(bool),
    Duration(bool),
    Source,
    Width(u32),
    Height(u32),
    SetSize(u32, u32, u32),
    Center(u32),
    ScaleAspect(u32),
    Parent,
    AddChild(u32, u32),
    Handler(u32),
    Connect(u32, u32),
    Set(u32, u32),
    Start(u32, u32, u32),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct State {
    running: bool,
    a: u32,
    b: u32,
    size: (u32, u32),
    centered: bool,
    aspect: bool,
    duration_ms: u32,
    /// Parents whose `"transition_stop"` handler is connected.
    connected: Vec<u32>,
}

#[derive(Debug)]
struct Model {
    source: u32,
    show: u32,
    hide: u32,
    /// Item durations: hide, show.
    durations: [u32; 2],
    /// Whether transitions have a signal handler.
    handlers: bool,
    states: RefCell<BTreeMap<u32, State>>,
    /// Active children of the scene, with their counts.
    children: RefCell<BTreeMap<u32, u32>>,
    calls: RefCell<Vec<Call>>,
    /// References the core holds, by source.
    refs: RefCell<BTreeMap<u32, u32>>,
}

impl Model {
    fn new(show: bool, hide: bool) -> Self {
        let model = Self {
            source: INPUT,
            show: if show { SHOW } else { NULL },
            hide: if hide { HIDE } else { NULL },
            durations: [0, 0],
            handlers: true,
            states: RefCell::default(),
            children: RefCell::default(),
            calls: RefCell::default(),
            refs: RefCell::default(),
        };
        for id in [SHOW, HIDE] {
            model.states.borrow_mut().insert(
                id,
                State {
                    size: (7, 9),
                    ..State::default()
                },
            );
        }
        model
    }

    fn log(&self, call: Call) {
        self.calls.borrow_mut().push(call);
    }

    fn state(&self, id: u32) -> State {
        self.states.borrow()[&id].clone()
    }

    fn child(&self, id: u32) -> u32 {
        self.children.borrow().get(&id).copied().unwrap_or(0)
    }

    fn take_ref(&self, id: u32) {
        if id != NULL {
            *self.refs.borrow_mut().entry(id).or_default() += 1;
        }
    }

    /// Whether the core gave back every reference it took.
    fn assert_released(&self) {
        assert!(
            self.refs.borrow().values().all(|&n| n == 0),
            "{:?}",
            self.refs
        );
    }

    fn take_calls(&self) -> Vec<Call> {
        std::mem::take(&mut *self.calls.borrow_mut())
    }

    fn assert_idle(&self, id: u32) {
        let state = self.state(id);
        assert!(!state.running);
        assert_eq!((state.a, state.b), (NULL, NULL));
        assert_eq!(self.child(id), 0);
    }

    fn assert_started(&self, id: u32, duration_ms: u32, a: u32, b: u32) {
        let state = self.state(id);
        assert!(state.running);
        assert_eq!(state.size, (INPUT_CX, INPUT_CY));
        assert!(state.centered);
        assert!(state.aspect);
        assert_eq!(state.duration_ms, duration_ms);
        assert_eq!((state.a, state.b), (a, b));
        assert_eq!(self.child(id), 1);
        assert_eq!(state.connected, [SCENE]);
    }
}

impl Transition for Model {
    type Source = u32;
    type Handler = u32;

    fn slot(&self, show: bool) -> u32 {
        self.log(Call::Slot(show));
        let id = if show { self.show } else { self.hide };
        self.take_ref(id);
        id
    }

    fn release(&self, transition: u32) {
        self.log(Call::Release(transition));
        if transition != NULL {
            let mut refs = self.refs.borrow_mut();
            let count = refs
                .get_mut(&transition)
                .expect("released without a reference");
            *count -= 1;
        }
    }

    fn running(&self, transition: u32) -> bool {
        self.log(Call::Running(transition));
        transition != NULL && self.state(transition).running
    }

    /// The `"transition_stop"` signal: each connected handler takes the
    /// transition out of its parent's active children and disconnects.
    fn force_stop(&self, transition: u32) {
        self.log(Call::ForceStop(transition));
        let parents = std::mem::take(
            &mut self
                .states
                .borrow_mut()
                .get_mut(&transition)
                .unwrap()
                .connected,
        );
        for parent in parents {
            assert_eq!(parent, SCENE);
            let mut children = self.children.borrow_mut();
            let count = children.entry(transition).or_default();
            *count = count.saturating_sub(1);
        }
    }

    fn clear(&self, transition: u32) {
        self.log(Call::Clear(transition));
        let mut states = self.states.borrow_mut();
        let state = states.get_mut(&transition).unwrap();
        state.a = NULL;
        state.b = NULL;
        state.running = false;
    }

    fn transition(&self, visible: bool) -> Option<u32> {
        self.log(Call::Transition(visible));
        let id = if visible { self.show } else { self.hide };
        self.take_ref(id);
        (id != NULL).then_some(id)
    }

    fn duration(&self, visible: bool) -> u32 {
        self.log(Call::Duration(visible));
        self.durations[usize::from(visible)]
    }

    fn source(&self) -> u32 {
        self.log(Call::Source);
        self.source
    }

    fn width(&self, source: u32) -> u32 {
        self.log(Call::Width(source));
        if source == INPUT { INPUT_CX } else { 0 }
    }

    fn height(&self, source: u32) -> u32 {
        self.log(Call::Height(source));
        if source == INPUT { INPUT_CY } else { 0 }
    }

    fn set_size(&self, transition: u32, cx: u32, cy: u32) {
        self.log(Call::SetSize(transition, cx, cy));
        self.states.borrow_mut().get_mut(&transition).unwrap().size = (cx, cy);
    }

    fn center(&self, transition: u32) {
        self.log(Call::Center(transition));
        self.states
            .borrow_mut()
            .get_mut(&transition)
            .unwrap()
            .centered = true;
    }

    fn scale_aspect(&self, transition: u32) {
        self.log(Call::ScaleAspect(transition));
        self.states
            .borrow_mut()
            .get_mut(&transition)
            .unwrap()
            .aspect = true;
    }

    fn parent(&self) -> u32 {
        self.log(Call::Parent);
        SCENE
    }

    fn add_active_child(&self, parent: u32, child: u32) {
        self.log(Call::AddChild(parent, child));
        assert_eq!(parent, SCENE);
        *self.children.borrow_mut().entry(child).or_default() += 1;
    }

    fn signal_handler(&self, source: u32) -> Option<u32> {
        self.log(Call::Handler(source));
        (self.handlers && source != NULL).then_some(source)
    }

    fn connect(&self, handler: u32, parent: u32) {
        self.log(Call::Connect(handler, parent));
        self.states
            .borrow_mut()
            .get_mut(&handler)
            .unwrap()
            .connected
            .push(parent);
    }

    fn set(&self, transition: u32, source: Option<u32>) {
        let source = source.unwrap_or(NULL);
        self.log(Call::Set(transition, source));
        let mut states = self.states.borrow_mut();
        let state = states.get_mut(&transition).unwrap();
        state.a = source;
        state.b = NULL;
    }

    fn start(&self, transition: u32, duration_ms: u32, dest: Option<u32>) {
        let dest = dest.unwrap_or(NULL);
        self.log(Call::Start(transition, duration_ms, dest));
        let mut states = self.states.borrow_mut();
        let state = states.get_mut(&transition).unwrap();
        state.b = dest;
        state.duration_ms = duration_ms;
        state.running = true;
    }
}

/// The stop checks of an item whose transitions are not running.
fn idle_prefix(model: &Model) -> Vec<Call> {
    vec![
        Call::Slot(true),
        Call::Running(model.show),
        Call::Release(model.show),
        Call::Slot(false),
        Call::Running(model.hide),
        Call::Release(model.hide),
    ]
}

#[test]
fn no_transition_does_nothing() {
    let model = Model::new(false, true);
    do_transition(&model, true);
    let mut expected = idle_prefix(&model);
    expected.push(Call::Transition(true));
    assert_eq!(model.take_calls(), expected);
    model.assert_idle(HIDE);
    assert_eq!(model.state(HIDE).size, (7, 9));
    assert!(!model.state(HIDE).centered);
}

#[test]
fn hide_runs_from_the_source() {
    let mut model = Model::new(true, true);
    model.durations[0] = 500;
    do_transition(&model, false);
    model.assert_started(HIDE, 500, INPUT, NULL);
    model.assert_idle(SHOW);
    let mut expected = idle_prefix(&model);
    expected.extend([
        Call::Transition(false),
        Call::Duration(false),
        Call::Source,
        Call::Width(INPUT),
        Call::Source,
        Call::Height(INPUT),
        Call::SetSize(HIDE, INPUT_CX, INPUT_CY),
        Call::Center(HIDE),
        Call::ScaleAspect(HIDE),
        Call::Parent,
        Call::AddChild(SCENE, HIDE),
        Call::Handler(HIDE),
        Call::Connect(HIDE, SCENE),
        Call::Source,
        Call::Set(HIDE, INPUT),
        Call::Start(HIDE, 500, NULL),
        Call::Release(HIDE),
    ]);
    assert_eq!(model.take_calls(), expected);
    model.force_stop(HIDE);
    assert_eq!(model.child(HIDE), 0);
}

#[test]
fn show_runs_to_the_source() {
    let model = Model::new(true, true);
    do_transition(&model, true);
    model.assert_started(SHOW, DEFAULT_DURATION_MS, NULL, INPUT);
    model.assert_idle(HIDE);
    let calls = model.take_calls();
    assert_eq!(
        calls[calls.len() - 4..],
        [
            Call::Set(SHOW, NULL),
            Call::Source,
            Call::Start(SHOW, 300, INPUT),
            Call::Release(SHOW),
        ]
    );
}

#[test]
fn zero_hide_duration_runs_300_ms() {
    let model = Model::new(false, true);
    do_transition(&model, false);
    model.assert_started(HIDE, 300, INPUT, NULL);
}

#[test]
fn running_hide_stops_for_show() {
    let mut model = Model::new(true, true);
    model.durations[1] = 700;
    do_transition(&model, false);
    model.take_calls();
    do_transition(&model, true);
    model.assert_idle(HIDE);
    model.assert_started(SHOW, 700, NULL, INPUT);
    assert_eq!(
        model.take_calls()[..8],
        [
            Call::Slot(true),
            Call::Running(SHOW),
            Call::Release(SHOW),
            Call::Slot(false),
            Call::Running(HIDE),
            Call::ForceStop(HIDE),
            Call::Clear(HIDE),
            Call::Release(HIDE),
        ]
    );
}

#[test]
fn running_show_stops_for_hide() {
    let model = Model::new(true, true);
    do_transition(&model, true);
    model.take_calls();
    do_transition(&model, false);
    model.assert_idle(SHOW);
    model.assert_started(HIDE, 300, INPUT, NULL);
    assert_eq!(
        model.take_calls()[..8],
        [
            Call::Slot(true),
            Call::Running(SHOW),
            Call::ForceStop(SHOW),
            Call::Clear(SHOW),
            Call::Release(SHOW),
            Call::Slot(false),
            Call::Running(HIDE),
            Call::Release(HIDE),
        ]
    );
}

#[test]
fn running_show_stops_without_hide() {
    let model = Model::new(true, false);
    do_transition(&model, true);
    model.take_calls();
    do_transition(&model, false);
    model.assert_idle(SHOW);
    assert_eq!(
        model.take_calls(),
        [
            Call::Slot(true),
            Call::Running(SHOW),
            Call::ForceStop(SHOW),
            Call::Clear(SHOW),
            Call::Release(SHOW),
            Call::Slot(false),
            Call::Running(NULL),
            Call::Release(NULL),
            Call::Transition(false),
        ]
    );
}

#[test]
fn running_transition_restarts() {
    let mut model = Model::new(false, true);
    model.durations[0] = 400;
    do_transition(&model, false);
    do_transition(&model, false);
    model.assert_started(HIDE, 400, INPUT, NULL);
}

#[test]
fn idle_transition_keeps_its_source() {
    let model = Model::new(true, true);
    model.states.borrow_mut().get_mut(&HIDE).unwrap().a = OTHER;
    do_transition(&model, true);
    assert_eq!(model.state(HIDE).a, OTHER);
    model.assert_started(SHOW, 300, NULL, INPUT);
    assert!(!model.take_calls().contains(&Call::Clear(HIDE)));
}

/// A transition without a signal handler starts without the handler.
#[test]
fn no_signal_handler_skips_the_connect() {
    let mut model = Model::new(false, true);
    model.handlers = false;
    do_transition(&model, false);
    let calls = model.take_calls();
    assert!(calls.contains(&Call::Handler(HIDE)));
    assert!(!calls.iter().any(|call| matches!(call, Call::Connect(..))));
    let state = model.state(HIDE);
    assert!(state.running);
    assert!(state.connected.is_empty());
    assert_eq!(model.child(HIDE), 1);
}

/// A NULL item source is passed on: size 0x0, hidden from and shown to NULL.
#[test]
fn null_item_source_is_passed_on() {
    for visible in [false, true] {
        let mut model = Model::new(true, true);
        model.source = NULL;
        do_transition(&model, visible);
        let id = if visible { SHOW } else { HIDE };
        let state = model.state(id);
        assert_eq!(state.size, (0, 0));
        assert_eq!((state.a, state.b), (NULL, NULL));
        assert!(state.running);
    }
}

/// Each reference the core takes is given back, after the last call that
/// uses that transition (#7783).
#[test]
fn every_reference_is_released_after_its_last_use() {
    for (show, hide) in [(false, false), (true, false), (false, true), (true, true)] {
        for visible in [false, true] {
            for running in [false, true] {
                let model = Model::new(show, hide);
                if running {
                    do_transition(&model, !visible);
                    model.take_calls();
                }
                do_transition(&model, visible);
                model.assert_released();
                let calls = model.take_calls();
                for id in [SHOW, HIDE] {
                    let uses = |call: &Call| match *call {
                        Call::Release(_) | Call::Slot(_) | Call::Transition(_) => false,
                        Call::Running(t)
                        | Call::ForceStop(t)
                        | Call::Clear(t)
                        | Call::Width(t)
                        | Call::Height(t)
                        | Call::Center(t)
                        | Call::ScaleAspect(t)
                        | Call::Handler(t) => t == id,
                        Call::SetSize(t, ..) | Call::Set(t, _) | Call::Start(t, ..) => t == id,
                        Call::AddChild(_, t) => t == id,
                        Call::Connect(..) | Call::Duration(_) | Call::Source | Call::Parent => {
                            false
                        }
                    };
                    if let Some(last) = calls.iter().rposition(uses) {
                        assert!(calls[last..].contains(&Call::Release(id)), "{calls:?}");
                    }
                }
            }
        }
    }
}
