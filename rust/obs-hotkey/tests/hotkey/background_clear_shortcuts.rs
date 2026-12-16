//! Tier 1: background shortcut clearing on a model array.
use obs_hotkey::background_clear_shortcuts::{Shortcuts, clear_shortcuts};

#[derive(Default)]
struct Model {
    triggers: Vec<Option<&'static str>>,
    capacity: usize,
    freed: Vec<Option<&'static str>>,
    emptied: usize,
}

impl Shortcuts for Model {
    type Trigger = Option<&'static str>;
    fn count(&self) -> usize {
        self.triggers.len()
    }
    fn trigger(&self, index: usize) -> Self::Trigger {
        self.triggers[index]
    }
    fn free(&mut self, trigger: Self::Trigger) {
        self.freed.push(trigger);
    }
    fn empty(&mut self) {
        // Storage stays: only the count drops.
        self.capacity = self.capacity.max(self.triggers.len());
        self.triggers.clear();
        self.emptied += 1;
    }
}

#[test]
fn frees_every_trigger_in_order_then_empties_once() {
    let mut model = Model {
        triggers: vec![Some("CTRL+a"), None, Some(""), Some("ALT+SHIFT+d")],
        ..Model::default()
    };
    clear_shortcuts(&mut model);
    assert_eq!(
        model.freed,
        [Some("CTRL+a"), None, Some(""), Some("ALT+SHIFT+d")]
    );
    assert_eq!(model.emptied, 1);
    assert_eq!(model.count(), 0);
    assert_eq!(model.capacity, 4);
}

#[test]
fn a_second_clear_frees_nothing_more() {
    let mut model = Model {
        triggers: vec![Some("e")],
        ..Model::default()
    };
    clear_shortcuts(&mut model);
    clear_shortcuts(&mut model);
    assert_eq!(model.freed, [Some("e")]);
    assert_eq!(model.emptied, 2);
}

#[test]
fn an_empty_array_is_still_emptied() {
    let mut model = Model::default();
    clear_shortcuts(&mut model);
    assert!(model.freed.is_empty());
    assert_eq!(model.emptied, 1);
}
