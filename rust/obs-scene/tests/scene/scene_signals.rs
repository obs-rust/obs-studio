//! Tier 1 for `signal_reorder()`, `signal_refresh()` and
//! `signal_item_remove()` through the safe core. The model records each
//! parent read and each signal, so the single read of the item's parent
//! (taken as it is, NULL included), the command, the scene each signal goes
//! to, the item an item remove carries, and the one signal per call are
//! pinned. The real signals stay Tier 2 (test_scene_reorder_items,
//! test_scene_reorder_items2, test_scene_canvas_characterization,
//! test_sceneitem_group_add_remove, test_sceneitem_group_ungroup,
//! test_scene_add_group, test_sceneitem_remove_internal, test_scene_destroy)
//! and Tier 3.
use core::ffi::CStr;

use obs_scene::scene_signals::{
    ITEM_REMOVE, REFRESH, REORDER, Signals, signal_item_remove, signal_refresh, signal_reorder,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Parent(u32),
    Signal(Option<u32>, &'static CStr),
    SignalItem(Option<u32>, &'static CStr, u32),
}

/// Items are indexes into `parents`; a scene is `None` for NULL.
#[derive(Debug, Default)]
struct Model {
    parents: Vec<Option<u32>>,
    calls: Vec<Call>,
}

impl Signals for Model {
    type Scene = Option<u32>;
    type Item = u32;

    fn parent(&mut self, item: u32) -> Option<u32> {
        self.calls.push(Call::Parent(item));
        self.parents[item as usize]
    }

    fn signal_parent(&mut self, scene: Option<u32>, command: &'static CStr) {
        self.calls.push(Call::Signal(scene, command));
    }

    fn signal_parent_item(&mut self, scene: Option<u32>, command: &'static CStr, item: u32) {
        self.calls.push(Call::SignalItem(scene, command, item));
    }
}

#[test]
fn commands_are_the_c_strings() {
    assert_eq!(REORDER, c"reorder");
    assert_eq!(REFRESH, c"refresh");
    assert_eq!(ITEM_REMOVE, c"item_remove");
}

#[test]
fn reorder_signals_the_items_parent_once() {
    let mut m = Model {
        parents: vec![Some(7), Some(9)],
        ..Model::default()
    };
    signal_reorder(&mut m, 1);
    assert_eq!(
        m.calls,
        vec![Call::Parent(1), Call::Signal(Some(9), REORDER)]
    );
}

#[test]
fn reorder_passes_a_null_parent_on_unchecked() {
    let mut m = Model {
        parents: vec![None],
        ..Model::default()
    };
    signal_reorder(&mut m, 0);
    assert_eq!(m.calls, vec![Call::Parent(0), Call::Signal(None, REORDER)]);
}

#[test]
fn refresh_signals_the_scene_without_reading_items() {
    let mut m = Model::default();
    signal_refresh(&mut m, Some(3));
    assert_eq!(m.calls, vec![Call::Signal(Some(3), REFRESH)]);
}

#[test]
fn refresh_passes_null_on_unchecked() {
    let mut m = Model::default();
    signal_refresh(&mut m, None);
    assert_eq!(m.calls, vec![Call::Signal(None, REFRESH)]);
}

#[test]
fn item_remove_signals_the_scene_with_the_item_and_reads_nothing() {
    let mut m = Model {
        parents: vec![Some(7), Some(9)],
        ..Model::default()
    };
    signal_item_remove(&mut m, Some(3), 1);
    assert_eq!(m.calls, vec![Call::SignalItem(Some(3), ITEM_REMOVE, 1)]);
}

#[test]
fn item_remove_passes_null_on_unchecked() {
    let mut m = Model {
        parents: vec![Some(7)],
        ..Model::default()
    };
    signal_item_remove(&mut m, None, 0);
    assert_eq!(m.calls, vec![Call::SignalItem(None, ITEM_REMOVE, 0)]);
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(128), failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn calls_in_sequence_each_signal_once(
        parents in prop::collection::vec(prop::option::of(0u32..8), 1..6),
        steps in prop::collection::vec((0u8..3, 0usize..6, prop::option::of(0u32..8)), 0..12),
    ) {
        let mut m = Model { parents: parents.clone(), ..Model::default() };
        let mut want = Vec::new();
        for (op, item, scene) in steps {
            let item = (item % parents.len()) as u32;
            match op {
                0 => {
                    signal_reorder(&mut m, item);
                    want.push(Call::Parent(item));
                    want.push(Call::Signal(parents[item as usize], REORDER));
                }
                1 => {
                    signal_refresh(&mut m, scene);
                    want.push(Call::Signal(scene, REFRESH));
                }
                _ => {
                    signal_item_remove(&mut m, scene, item);
                    want.push(Call::SignalItem(scene, ITEM_REMOVE, item));
                }
            }
        }
        prop_assert_eq!(m.calls, want);
    }
}
