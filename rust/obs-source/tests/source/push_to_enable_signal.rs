//! Tier 1: `obs_source::push_to_enable_signal` over a recording model of
//! the fixed calldata and the source's signal handler, mirroring
//! `test_source_push_to_enable_signal`: `source` then `enabled`, then one
//! emission, for both values.
use core::ffi::CStr;
use obs_source::push_to_enable_signal::{Calldata, signal_changed};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Event {
    Source(&'static CStr),
    Bool(&'static CStr, bool),
    Emit,
}

#[derive(Default)]
struct Model {
    events: Vec<Event>,
}

impl Calldata for Model {
    fn set_source(&mut self, name: &'static CStr) {
        self.events.push(Event::Source(name));
    }
    fn set_bool(&mut self, name: &'static CStr, value: bool) {
        self.events.push(Event::Bool(name, value));
    }
    fn emit(&mut self) {
        self.events.push(Event::Emit);
    }
}

fn run(enabled: bool) -> Vec<Event> {
    let mut model = Model::default();
    signal_changed(&mut model, enabled);
    model.events
}

/// signal_per_change: a change to true carries the source then `enabled`
/// true, and emits once, after both are set.
#[test]
fn signal_per_change_enabled() {
    assert_eq!(
        run(true),
        [
            Event::Source(c"source"),
            Event::Bool(c"enabled", true),
            Event::Emit,
        ]
    );
}

/// signal_per_change: a change to false carries `enabled` false.
#[test]
fn signal_per_change_disabled() {
    assert_eq!(
        run(false),
        [
            Event::Source(c"source"),
            Event::Bool(c"enabled", false),
            Event::Emit,
        ]
    );
}

/// Each call builds its own calldata: nothing carries over between calls.
#[test]
fn every_call_is_independent() {
    let mut model = Model::default();
    for enabled in [true, false, false, true] {
        signal_changed(&mut model, enabled);
    }
    let expected: Vec<Event> = [true, false, false, true]
        .into_iter()
        .flat_map(|enabled| {
            [
                Event::Source(c"source"),
                Event::Bool(c"enabled", enabled),
                Event::Emit,
            ]
        })
        .collect();
    assert_eq!(model.events, expected);
}
