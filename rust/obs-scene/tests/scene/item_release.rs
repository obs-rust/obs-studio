//! Tier 1 mirrors test_sceneitem_release.c through the safe core. The item is
//! a model with the fields that test watches (its count, the source,
//! transitions and private settings it holds, its hotkey pair, its rename
//! connection, its texrender and audio actions); the real layout, the atomic
//! and the libobs calls stay Tier 2 and Tier 3.
use core::ffi::c_long;
use obs_scene::item_release::{Item, Step, release};
use std::cell::{Cell, RefCell};

/// What the model records, in call order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Decrement,
    Has(Step),
    Run(Step),
}

/// The model item: the C test's observable state.
#[derive(Debug, Default)]
struct Model {
    count: Cell<c_long>,
    texrender: bool,
    show_transition: bool,
    hide_transition: bool,
    source: bool,
    /// References the item holds on its source, transitions and settings.
    source_refs: Cell<u32>,
    show_refs: Cell<u32>,
    hide_refs: Cell<u32>,
    settings_refs: Cell<u32>,
    hotkeys: Cell<bool>,
    renamed_connected: Cell<bool>,
    allocations: Cell<u32>,
    freed: Cell<bool>,
    calls: RefCell<Vec<Call>>,
}

impl Model {
    /// A held item: all four conditional fields set, one reference each.
    fn full(count: c_long) -> Self {
        let model = Self {
            texrender: true,
            show_transition: true,
            hide_transition: true,
            source: true,
            ..Self::default()
        };
        model.count.set(count);
        model.source_refs.set(1);
        model.show_refs.set(1);
        model.hide_refs.set(1);
        model.settings_refs.set(1);
        model.hotkeys.set(true);
        model.renamed_connected.set(true);
        // The item itself, its texrender and its queued audio action.
        model.allocations.set(3);
        model
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.borrow().clone()
    }
}

fn take(cell: &Cell<u32>) {
    cell.set(
        cell.get()
            .checked_sub(1)
            .expect("a reference given back twice"),
    );
}

impl Item for Model {
    fn decrement(&self) -> c_long {
        assert!(!self.freed.get(), "the item was used after its free");
        self.calls.borrow_mut().push(Call::Decrement);
        let count = self.count.get().wrapping_sub(1);
        self.count.set(count);
        count
    }

    fn has(&self, step: Step) -> bool {
        assert!(!self.freed.get(), "the item was used after its free");
        self.calls.borrow_mut().push(Call::Has(step));
        match step {
            Step::Texrender => self.texrender,
            Step::ShowTransition => self.show_transition,
            Step::HideTransition => self.hide_transition,
            Step::Source => self.source,
            other => panic!("{other:?} has no condition"),
        }
    }

    fn run(&self, step: Step) {
        assert!(!self.freed.get(), "the item was used after its free");
        self.calls.borrow_mut().push(Call::Run(step));
        match step {
            Step::Texrender | Step::AudioActions => {
                let allocations = self.allocations.get();
                self.allocations.set(allocations.checked_sub(1).unwrap());
            }
            Step::PrivateSettings => take(&self.settings_refs),
            Step::Hotkeys => self.hotkeys.set(false),
            Step::ActionsMutex => {}
            Step::RenameHandler => self.renamed_connected.set(false),
            Step::ShowTransition => take(&self.show_refs),
            Step::HideTransition => take(&self.hide_refs),
            Step::Source => take(&self.source_refs),
            Step::Free => {
                take(&self.allocations);
                self.freed.set(true);
            }
        }
    }
}

/// The destroy's calls for an item with these conditional fields set: each
/// condition asked right before its step, in the C's order.
fn destroy_calls(texrender: bool, show: bool, hide: bool, source: bool) -> Vec<Call> {
    let mut calls = vec![Call::Decrement, Call::Has(Step::Texrender)];
    if texrender {
        calls.push(Call::Run(Step::Texrender));
    }
    calls.extend([
        Call::Run(Step::PrivateSettings),
        Call::Run(Step::Hotkeys),
        Call::Run(Step::ActionsMutex),
        Call::Run(Step::RenameHandler),
    ]);
    for (step, set) in [
        (Step::ShowTransition, show),
        (Step::HideTransition, hide),
        (Step::Source, source),
    ] {
        calls.push(Call::Has(step));
        if set {
            calls.push(Call::Run(step));
        }
    }
    calls.extend([Call::Run(Step::AudioActions), Call::Run(Step::Free)]);
    calls
}

/// Mirrors null_is_silent: the absent item is never touched.
#[test]
fn test_sceneitem_release_null_is_silent() {
    struct Untouchable;
    impl Item for Untouchable {
        fn decrement(&self) -> c_long {
            panic!("a NULL item must not be decremented")
        }
        fn has(&self, _: Step) -> bool {
            panic!("a NULL item must not be read")
        }
        fn run(&self, _: Step) {
            panic!("a NULL item must not be destroyed")
        }
    }
    release(None::<&Untouchable>);
}

/// Mirrors only_the_last_release_destroys: releases that leave the count
/// positive, or take a count at or below 0 further down, decrement once and
/// touch nothing else; the release that reaches 0 destroys.
#[test]
fn test_sceneitem_release_only_the_last_release_destroys() {
    let model = Model::full(4);
    for expected in [3, 2, 1] {
        release(Some(&model));
        assert_eq!(model.count.get(), expected);
        assert_eq!(model.calls(), [Call::Decrement]);
        assert!(model.hotkeys.get() && model.renamed_connected.get());
        assert_eq!(model.source_refs.get(), 1);
        model.calls.borrow_mut().clear();
    }
    for count in [0, -1, -5, c_long::MIN + 1] {
        model.count.set(count);
        release(Some(&model));
        assert_eq!(model.count.get(), count - 1);
        assert_eq!(model.calls(), [Call::Decrement], "count {count}");
        assert!(!model.freed.get());
        model.calls.borrow_mut().clear();
    }
    model.count.set(1);
    release(Some(&model));
    assert_eq!(model.count.get(), 0);
    assert_eq!(model.calls(), destroy_calls(true, true, true, true));
    assert!(model.freed.get());
}

/// Mirrors last_release_frees_what_the_item_holds: every reference the item
/// holds is given back once, the hotkey pair and the rename connection go,
/// and the texrender, the audio actions and the item are freed.
#[test]
fn test_sceneitem_release_last_release_frees_what_the_item_holds() {
    let model = Model::full(1);
    release(Some(&model));
    assert_eq!(model.source_refs.get(), 0);
    assert_eq!(model.show_refs.get(), 0);
    assert_eq!(model.hide_refs.get(), 0);
    assert_eq!(model.settings_refs.get(), 0);
    assert!(!model.hotkeys.get());
    assert!(!model.renamed_connected.get());
    assert_eq!(model.allocations.get(), 0);
    assert!(model.freed.get());
}

/// Mirrors source_outlives_the_item: an item without transitions or a
/// texrender gives back only its source reference among the conditional
/// fields, and is freed.
#[test]
fn test_sceneitem_release_source_outlives_the_item() {
    let model = Model {
        source: true,
        ..Model::default()
    };
    model.count.set(1);
    model.source_refs.set(1);
    model.settings_refs.set(1);
    model.allocations.set(2);
    release(Some(&model));
    assert_eq!(model.calls(), destroy_calls(false, false, false, true));
    assert_eq!(model.source_refs.get(), 0);
    assert!(model.freed.get());
}

/// New edge: every combination of the four conditional fields runs exactly
/// the steps whose fields are set, each asked right before it, in order.
#[test]
fn every_conditional_combination_keeps_the_order() {
    for bits in 0..16u8 {
        let set = |bit: u8| bits & (1 << bit) != 0;
        let model = Model {
            texrender: set(0),
            show_transition: set(1),
            hide_transition: set(2),
            source: set(3),
            ..Model::default()
        };
        model.count.set(1);
        model.source_refs.set(1);
        model.show_refs.set(1);
        model.hide_refs.set(1);
        model.settings_refs.set(1);
        model.allocations.set(3);
        release(Some(&model));
        assert_eq!(
            model.calls(),
            destroy_calls(set(0), set(1), set(2), set(3)),
            "bits {bits:#06b}"
        );
    }
}

/// The step numbering is the C adapter's, and only the four guarded fields
/// are conditional.
#[test]
fn steps_are_numbered_in_c_order() {
    for (index, step) in Step::ORDER.into_iter().enumerate() {
        assert_eq!(step as usize, index);
        assert_eq!(
            step.conditional(),
            matches!(
                step,
                Step::Texrender | Step::ShowTransition | Step::HideTransition | Step::Source
            ),
            "{step:?}"
        );
    }
}
