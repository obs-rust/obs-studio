//! Tier 1 mirrors test_sceneitem_transition_stop.c through the safe core.
//! The model is a scene's active children (one count per source) and the
//! `"transition_stop"` connections of this handler (source, parent); the real
//! calldata, active-child walk and signal handlers stay Tier 2 and Tier 3.
use obs_scene::item_transition_stop::{Stop, transition_stop};
use std::cell::RefCell;
use std::collections::BTreeMap;

/// Model sources: 0 is NULL.
const NULL: u32 = 0;
const SCENE: u32 = 1;
const TRANSITION: u32 = 2;
const OTHER: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Transition,
    Remove { parent: u32, child: u32 },
    Handler(u32),
    Disconnect { source: u32, parent: u32 },
}

#[derive(Debug, Default)]
struct Model {
    /// What the signal's calldata names as `"source"`.
    source: u32,
    /// The active children of each parent, with their counts.
    children: RefCell<BTreeMap<(u32, u32), u32>>,
    /// (source, parent) pairs this handler is connected with.
    connections: RefCell<Vec<(u32, u32)>>,
    calls: RefCell<Vec<Call>>,
}

impl Model {
    /// A scene with `transition` started on one of its items:
    /// `obs_sceneitem_do_transition()` made it an active child and connected
    /// the handler.
    fn started() -> Self {
        let model = Self::default();
        model.add_child(SCENE, TRANSITION);
        model.connections.borrow_mut().push((TRANSITION, SCENE));
        model
    }

    fn add_child(&self, parent: u32, child: u32) {
        *self
            .children
            .borrow_mut()
            .entry((parent, child))
            .or_default() += 1;
    }

    fn child(&self, parent: u32, child: u32) -> u32 {
        self.children
            .borrow()
            .get(&(parent, child))
            .copied()
            .unwrap_or(0)
    }

    fn connected(&self, source: u32, parent: u32) -> bool {
        self.connections.borrow().contains(&(source, parent))
    }

    /// The signal of `emitter` with `source` in its calldata, as
    /// signal_handler_signal() runs it: only while this handler is
    /// connected there, once per connection.
    fn emit(&mut self, emitter: u32, source: u32) {
        self.source = source;
        let parents: Vec<u32> = self
            .connections
            .borrow()
            .iter()
            .filter(|(connected, _)| *connected == emitter)
            .map(|(_, parent)| *parent)
            .collect();
        for parent in parents {
            transition_stop(&*self, parent);
        }
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.borrow().clone()
    }
}

impl Stop for Model {
    type Source = u32;
    type Handler = u32;

    fn transition(&self) -> u32 {
        self.calls.borrow_mut().push(Call::Transition);
        self.source
    }

    fn remove_active_child(&self, parent: u32, child: u32) {
        self.calls.borrow_mut().push(Call::Remove { parent, child });
        if parent == NULL || child == NULL {
            return;
        }
        if let Some(count) = self.children.borrow_mut().get_mut(&(parent, child)) {
            *count = count.saturating_sub(1);
        }
    }

    fn signal_handler(&self, source: u32) -> Option<u32> {
        self.calls.borrow_mut().push(Call::Handler(source));
        (source != NULL).then_some(source)
    }

    fn disconnect(&self, handler: u32, parent: u32) {
        self.calls.borrow_mut().push(Call::Disconnect {
            source: handler,
            parent,
        });
        let mut connections = self.connections.borrow_mut();
        if let Some(at) = connections
            .iter()
            .position(|&pair| pair == (handler, parent))
        {
            connections.remove(at);
        }
    }
}

/// The C's order: the calldata read, the removal, the handler, the
/// disconnect.
fn stop_calls(source: u32, parent: u32) -> Vec<Call> {
    vec![
        Call::Transition,
        Call::Remove {
            parent,
            child: source,
        },
        Call::Handler(source),
        Call::Disconnect { source, parent },
    ]
}

/// hide_transition_stops_once and show_transition_stops_once: the stop takes
/// the transition out of the scene's active children and disconnects the
/// handler, so a second stop changes nothing.
#[test]
fn stops_once() {
    let mut model = Model::started();
    model.emit(TRANSITION, TRANSITION);
    assert_eq!(model.child(SCENE, TRANSITION), 0);
    assert!(!model.connected(TRANSITION, SCENE));
    assert_eq!(model.calls(), stop_calls(TRANSITION, SCENE));

    model.add_child(SCENE, TRANSITION);
    model.emit(TRANSITION, TRANSITION);
    assert_eq!(model.child(SCENE, TRANSITION), 1);
    assert_eq!(model.calls(), stop_calls(TRANSITION, SCENE));
}

/// removes_the_calldata_source: another source in the calldata leaves the
/// scene's active children; the transition stays and the handler stays
/// connected to it.
#[test]
fn removes_the_calldata_source() {
    let mut model = Model::started();
    model.add_child(SCENE, OTHER);
    model.emit(TRANSITION, OTHER);
    assert_eq!(model.child(SCENE, OTHER), 0);
    assert_eq!(model.child(SCENE, TRANSITION), 1);
    assert!(model.connected(TRANSITION, SCENE));
    assert_eq!(model.calls(), stop_calls(OTHER, SCENE));

    model.calls.borrow_mut().clear();
    model.emit(TRANSITION, TRANSITION);
    assert_eq!(model.child(SCENE, TRANSITION), 0);
    assert!(!model.connected(TRANSITION, SCENE));
    assert_eq!(model.calls(), stop_calls(TRANSITION, SCENE));
}

/// null_calldata_source_keeps_the_handler: a NULL `"source"` is still passed
/// to the removal and the handler lookup, which has nothing to disconnect.
#[test]
fn null_calldata_source_keeps_the_handler() {
    let mut model = Model::started();
    model.emit(TRANSITION, NULL);
    assert_eq!(model.child(SCENE, TRANSITION), 1);
    assert!(model.connected(TRANSITION, SCENE));
    assert_eq!(
        model.calls(),
        [
            Call::Transition,
            Call::Remove {
                parent: SCENE,
                child: NULL
            },
            Call::Handler(NULL),
        ]
    );

    model.emit(TRANSITION, TRANSITION);
    assert_eq!(model.child(SCENE, TRANSITION), 0);
    assert!(!model.connected(TRANSITION, SCENE));
}

/// One transition in two scenes: each connection carries its own parent, so
/// a stop removes the transition from both and disconnects both.
#[test]
fn each_parent_is_its_own_connection() {
    const SECOND: u32 = 4;
    let mut model = Model::started();
    model.add_child(SECOND, TRANSITION);
    model.connections.borrow_mut().push((TRANSITION, SECOND));
    model.emit(TRANSITION, TRANSITION);
    assert_eq!(model.child(SCENE, TRANSITION), 0);
    assert_eq!(model.child(SECOND, TRANSITION), 0);
    assert!(model.connections.borrow().is_empty());
    let mut expected = stop_calls(TRANSITION, SCENE);
    expected.extend(stop_calls(TRANSITION, SECOND));
    assert_eq!(model.calls(), expected);
}

/// The parent is passed through unchanged, NULL too: the C does not check
/// its data.
#[test]
fn null_parent_is_passed_on() {
    let mut model = Model::started();
    model.connections.borrow_mut().push((TRANSITION, NULL));
    model.connections.borrow_mut().remove(0);
    model.emit(TRANSITION, TRANSITION);
    assert_eq!(model.child(SCENE, TRANSITION), 1);
    assert!(model.connections.borrow().is_empty());
    assert_eq!(model.calls(), stop_calls(TRANSITION, NULL));
}
