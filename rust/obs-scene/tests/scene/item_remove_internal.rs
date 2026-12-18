//! Tier 1 mirrors test_sceneitem_remove_internal.c through the safe core.
//! The model is one item in a scene's list (or a group's scene's list) with
//! its removed, selected and visible flags and its two transitions. Every
//! read and call is logged in order; the deselect signals only a selected
//! item that still has a parent, as `obs_sceneitem_select()` does, the
//! detach drops the item from the list and clears its parent, as
//! `detach_sceneitem()` does, and each signal records what a handler would
//! see. The real items, signals and releases stay Tier 2 and Tier 3.

use obs_scene::item_remove_internal::{RemoveInternal, remove_internal};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Seen {
    removed: bool,
    parent: Option<usize>,
    selected: bool,
    visible: bool,
    listed: bool,
    show: bool,
    hide: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Parent,
    SetRemoved,
    Select(bool),
    SetVisibility(bool),
    Detach,
    ItemRemove(Option<usize>),
    ClearTransition(bool),
    /// The parent's `item_deselect` (from inside `Select`).
    Deselected(Seen),
    /// The parent's `item_remove` (from inside `ItemRemove`).
    Removed(Seen),
}
use Call::*;

const ITEM: usize = 7;

#[derive(Clone, Debug)]
struct Model {
    parent: Option<usize>,
    list: Vec<usize>,
    removed: bool,
    selected: bool,
    visible: bool,
    show: bool,
    hide: bool,
    log: Vec<Call>,
}

impl Model {
    /// The item in scene `scene` at `at` of a list of `len` (`ITEM` and
    /// others).
    fn new(
        scene: usize,
        len: usize,
        at: usize,
        selected: bool,
        visible: bool,
        show: bool,
        hide: bool,
    ) -> Self {
        let mut list: Vec<usize> = (0..len).filter(|&i| i != ITEM).take(len - 1).collect();
        list.insert(at, ITEM);
        Self {
            parent: Some(scene),
            list,
            removed: false,
            selected,
            visible,
            show,
            hide,
            log: Vec::new(),
        }
    }

    fn seen(&self) -> Seen {
        Seen {
            removed: self.removed,
            parent: self.parent,
            selected: self.selected,
            visible: self.visible,
            listed: self.list.contains(&ITEM),
            show: self.show,
            hide: self.hide,
        }
    }

    fn assert_item(item: usize) {
        assert_eq!(item, ITEM, "only the item being unlinked is touched");
    }
}

impl RemoveInternal for Model {
    type Scene = Option<usize>;
    type Item = usize;

    fn parent(&mut self, item: usize) -> Option<usize> {
        Self::assert_item(item);
        self.log.push(Parent);
        self.parent
    }

    fn set_removed(&mut self, item: usize) {
        Self::assert_item(item);
        self.log.push(SetRemoved);
        self.removed = true;
    }

    fn select(&mut self, item: usize, selected: bool) {
        Self::assert_item(item);
        self.log.push(Select(selected));
        if self.selected != selected && self.parent.is_some() {
            self.selected = selected;
            assert!(!selected, "the unlink only deselects");
            let seen = self.seen();
            self.log.push(Deselected(seen));
        }
    }

    fn set_visibility(&mut self, item: usize, visible: bool) {
        Self::assert_item(item);
        self.log.push(SetVisibility(visible));
        self.visible = visible;
    }

    fn detach(&mut self, item: usize) {
        Self::assert_item(item);
        assert!(self.parent.is_some(), "the item is detached once");
        self.log.push(Detach);
        self.list.retain(|&i| i != ITEM);
        self.parent = None;
    }

    fn signal_item_remove(&mut self, parent: Option<usize>, item: usize) {
        Self::assert_item(item);
        self.log.push(ItemRemove(parent));
        let seen = self.seen();
        self.log.push(Removed(seen));
    }

    fn clear_transition(&mut self, item: usize, show: bool) {
        Self::assert_item(item);
        self.log.push(ClearTransition(show));
        if show {
            self.show = false;
        } else {
            self.hide = false;
        }
    }
}

/// The C call sequence for an item of `scene`.
fn expected(scene: usize, selected: bool, visible: bool, show: bool, hide: bool) -> Vec<Call> {
    let mut log = vec![Parent, SetRemoved, Select(false)];
    if selected {
        log.push(Deselected(Seen {
            removed: true,
            parent: Some(scene),
            selected: false,
            visible,
            listed: true,
            show,
            hide,
        }));
    }
    log.extend([
        SetVisibility(false),
        Detach,
        ItemRemove(Some(scene)),
        Removed(Seen {
            removed: true,
            parent: None,
            selected: false,
            visible: false,
            listed: false,
            show,
            hide,
        }),
        ClearTransition(true),
        ClearTransition(false),
    ]);
    log
}

fn run(mut model: Model) -> Model {
    remove_internal(&mut model, ITEM);
    model
}

fn assert_done(model: &Model) {
    assert!(model.removed);
    assert_eq!(model.parent, None);
    assert!(!model.selected);
    assert!(!model.visible);
    assert!(!model.list.contains(&ITEM));
    assert!(!model.show);
    assert!(!model.hide);
}

// selected_visible_item_with_transitions: the deselect sees the item
// removed, listed, parented, visible, with both transitions; the
// item_remove carries the old parent and sees it unlinked, hidden, with
// both transitions still set; both are cleared after.
#[test]
fn selected_visible_item_with_transitions() {
    let model = run(Model::new(1, 2, 0, true, true, true, true));
    assert_eq!(model.log, expected(1, true, true, true, true));
    assert_done(&model);
    assert_eq!(model.list, vec![0]);
}

// hidden_unselected_item_only_signals_remove: no deselect; the neighbours
// stay in order.
#[test]
fn hidden_unselected_item_only_signals_remove() {
    let model = run(Model::new(1, 3, 1, false, false, false, false));
    assert_eq!(model.log, expected(1, false, false, false, false));
    assert!(!model.log.iter().any(|c| matches!(c, Deselected(_))));
    assert_done(&model);
    assert_eq!(model.list, vec![0, 1]);
}

// group_item_goes_from_the_group_scene: the same steps on the group's scene.
#[test]
fn group_item_goes_from_the_group_scene() {
    let model = run(Model::new(9, 1, 0, true, true, true, false));
    assert_eq!(model.log, expected(9, true, true, true, false));
    assert_done(&model);
    assert!(model.list.is_empty());
}

// scene_destroy_unlinks_each_item: each item of the walk is one unlink.
#[test]
fn each_item_of_a_destroy_is_one_unlink() {
    let a = run(Model::new(3, 2, 0, true, true, true, true));
    assert_eq!(a.log, expected(3, true, true, true, true));
    let b = run(Model::new(3, 1, 0, false, false, false, false));
    assert_eq!(b.log, expected(3, false, false, false, false));
}

// The parent is read before anything changes and is the one signalled,
// although the detach cleared it.
#[test]
fn signals_the_parent_read_first() {
    let model = run(Model::new(5, 1, 0, false, true, false, false));
    assert_eq!(model.log[0], Parent);
    let detach = model.log.iter().position(|c| *c == Detach).unwrap();
    let signal = model
        .log
        .iter()
        .position(|c| *c == ItemRemove(Some(5)))
        .unwrap();
    assert!(detach < signal);
}

// The transitions are cleared last, show first.
#[test]
fn clears_show_then_hide_last() {
    let model = run(Model::new(0, 1, 0, true, true, true, true));
    let n = model.log.len();
    assert_eq!(
        model.log[n - 2..],
        [ClearTransition(true), ClearTransition(false)]
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn any_item_state_follows_the_c_sequence(
        scene in 0usize..4,
        len in 1usize..6,
        at_seed in 0usize..6,
        selected in any::<bool>(),
        visible in any::<bool>(),
        show in any::<bool>(),
        hide in any::<bool>(),
    ) {
        let at = at_seed % len;
        let model = run(Model::new(scene, len, at, selected, visible, show, hide));
        prop_assert_eq!(&model.log, &expected(scene, selected, visible, show, hide));
        prop_assert!(model.removed && model.parent.is_none() && !model.show && !model.hide);
        prop_assert_eq!(model.list.len(), len - 1);
    }
}
