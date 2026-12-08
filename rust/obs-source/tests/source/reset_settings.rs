//! Tier 1 mirrors of test_source_reset_settings.c over a model source: the
//! stored and incoming settings are maps, the clear empties the stored map,
//! and the update merges the incoming map (when there is one) into the
//! stored one, as the ported `obs_source_update()` does. Every call is
//! recorded in order.
use core::cell::RefCell;
use core::ffi::CStr;
use obs_source::reset_settings::{Source, reset_settings};
use std::collections::BTreeMap;
use std::rc::Rc;

type Settings = BTreeMap<&'static str, i64>;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
    Log(&'static CStr),
    Clear,
    Update(Settings),
}

struct Model {
    stored: Rc<RefCell<Settings>>,
    /// The caller's settings: NULL, a separate object, or the stored one.
    incoming: Option<Rc<RefCell<Settings>>>,
    events: RefCell<Vec<Event>>,
}

impl Model {
    fn new(incoming: Option<&[(&'static str, i64)]>) -> Self {
        Self {
            stored: Rc::new(RefCell::new(settings(&[("old", 1)]))),
            incoming: incoming.map(|pairs| Rc::new(RefCell::new(settings(pairs)))),
            events: RefCell::new(Vec::new()),
        }
    }

    fn aliased() -> Self {
        let mut model = Self::new(None);
        model.incoming = Some(Rc::clone(&model.stored));
        model
    }

    fn push(&self, event: Event) {
        self.events.borrow_mut().push(event);
    }

    fn take(&self) -> Vec<Event> {
        self.events.take()
    }
}

impl Source for Model {
    fn clear_settings(&self) {
        self.push(Event::Clear);
        self.stored.borrow_mut().clear();
    }

    fn update(&self) {
        if let Some(incoming) = &self.incoming {
            let merged = incoming.borrow().clone();
            self.stored.borrow_mut().extend(merged);
        }
        self.push(Event::Update(self.stored.borrow().clone()));
    }
}

fn settings(pairs: &[(&'static str, i64)]) -> Settings {
    pairs.iter().copied().collect()
}

fn run(model: Option<&Model>) -> Vec<Event> {
    let logged = RefCell::new(Vec::new());
    reset_settings(model, |name| logged.borrow_mut().push(Event::Log(name)));
    let mut events = logged.take();
    if let Some(model) = model {
        events.extend(model.take());
    }
    events
}

#[test]
fn null_source_logs_the_caller() {
    assert_eq!(
        run(None::<&Model>),
        [Event::Log(c"obs_source_reset_settings")]
    );
}

#[test]
fn clears_before_update() {
    let model = Model::new(Some(&[("new", 42)]));
    assert_eq!(
        run(Some(&model)),
        [Event::Clear, Event::Update(settings(&[("new", 42)]))]
    );
    // The replacement is applied by copy, not modified.
    let incoming = model.incoming.as_ref().expect("incoming settings");
    assert_eq!(*incoming.borrow(), settings(&[("new", 42)]));
    assert_eq!(*model.stored.borrow(), settings(&[("new", 42)]));
}

#[test]
fn null_settings_clears_and_still_updates() {
    let model = Model::new(None);
    assert_eq!(
        run(Some(&model)),
        [Event::Clear, Event::Update(Settings::new())]
    );
    assert!(model.stored.borrow().is_empty());
}

#[test]
fn own_settings_alias_ends_empty() {
    // Characterized, not endorsed: the clear empties the aliased input
    // before the merge, so nothing survives.
    let model = Model::aliased();
    assert_eq!(
        run(Some(&model)),
        [Event::Clear, Event::Update(Settings::new())]
    );
    assert!(model.stored.borrow().is_empty());
}

#[test]
fn every_call_clears_exactly_once_then_updates_once() {
    let model = Model::new(Some(&[("a", 1), ("old", 7)]));
    for _ in 0..3 {
        let events = run(Some(&model));
        assert_eq!(events.len(), 2);
        assert_eq!(events.first(), Some(&Event::Clear));
        assert_eq!(
            events.get(1),
            Some(&Event::Update(settings(&[("a", 1), ("old", 7)])))
        );
    }
}
