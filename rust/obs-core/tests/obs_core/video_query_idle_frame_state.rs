//! Tier 1: `obs_core::video_query_idle_frame_state`, the safe core of
//! `obs_video_query_idle_frame_state()` (#7439).
//!
//! The `characterization_*` cases port the seven cases of the unchanged
//! `test/cmocka/test_video_query_idle_frame_state.c` onto a recording host,
//! with the same call sequences: no displays or callbacks, enabled displays
//! counted in list order, only disabled displays, the sticky `saw_display`
//! after the last display is gone, a NULL `saw_display`, invalid core data
//! and the callback counts. The host asserts the lock discipline on every
//! call: the display list and each enabled flag read only under
//! `displays_mutex`, the counts only under `draw_callbacks_mutex`, and the
//! two never nested.
//!
//! The `edge_*` proptest runs any core (valid or not, any list order and
//! enabled set, any counts, any `saw_display`) against a model of the C.

use obs_core::video_query_idle_frame_state::{Host, IdleFrameState, query};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    LockDisplays,
    UnlockDisplays,
    Enabled(usize),
    LockCallbacks,
    UnlockCallbacks,
}
use Event::*;

/// The core data: the valid flag, the displays linked in `order` (each
/// enabled or not) and the two callback counts.
#[derive(Debug, Default)]
struct Core {
    valid: bool,
    order: Vec<usize>,
    enabled: Vec<bool>,
    draws: usize,
    rendereds: usize,
    displays_locked: bool,
    callbacks_locked: bool,
    events: Vec<Event>,
}

impl Core {
    fn new(order: &[usize], enabled: &[bool]) -> Self {
        Self {
            valid: true,
            order: order.to_vec(),
            enabled: enabled.to_vec(),
            ..Self::default()
        }
    }
}

impl Host for Core {
    type Display = usize;
    fn valid(&mut self) -> bool {
        self.valid
    }
    fn lock_displays(&mut self) {
        assert!(
            !self.displays_locked && !self.callbacks_locked,
            "never nested"
        );
        self.displays_locked = true;
        self.events.push(LockDisplays);
    }
    fn unlock_displays(&mut self) {
        assert!(self.displays_locked);
        self.displays_locked = false;
        self.events.push(UnlockDisplays);
    }
    fn first_display(&mut self) -> Option<usize> {
        assert!(
            self.displays_locked,
            "the list is read under displays_mutex"
        );
        self.order.first().copied()
    }
    fn next_display(&mut self, display: usize) -> Option<usize> {
        assert!(
            self.displays_locked,
            "the list is read under displays_mutex"
        );
        let at = self.order.iter().position(|&d| d == display).unwrap();
        self.order.get(at + 1).copied()
    }
    fn display_enabled(&mut self, display: usize) -> bool {
        assert!(self.displays_locked, "enabled is read under displays_mutex");
        self.events.push(Enabled(display));
        self.enabled[display]
    }
    fn lock_callbacks(&mut self) {
        assert!(
            !self.displays_locked && !self.callbacks_locked,
            "never nested"
        );
        self.callbacks_locked = true;
        self.events.push(LockCallbacks);
    }
    fn unlock_callbacks(&mut self) {
        assert!(self.callbacks_locked);
        self.callbacks_locked = false;
        self.events.push(UnlockCallbacks);
    }
    fn draw_callbacks(&mut self) -> usize {
        assert!(
            self.callbacks_locked,
            "counts are read under draw_callbacks_mutex"
        );
        self.draws
    }
    fn rendered_callbacks(&mut self) -> usize {
        assert!(
            self.callbacks_locked,
            "counts are read under draw_callbacks_mutex"
        );
        self.rendereds
    }
}

/// Runs the query and checks the trace and that both mutexes are free.
fn run(core: &mut Core, saw: Option<&mut bool>, expected: &[Event]) -> IdleFrameState {
    core.events.clear();
    let state = query(core, saw);
    assert_eq!(core.events, expected);
    assert!(!core.displays_locked && !core.callbacks_locked);
    state
}

fn state(managed: bool, enabled: usize, draws: usize, rendereds: usize) -> IdleFrameState {
    IdleFrameState {
        display_managed: managed,
        enabled_displays: enabled,
        draw_callbacks: draws,
        rendered_callbacks: rendereds,
    }
}

#[test]
fn characterization_no_displays_no_callbacks() {
    let mut core = Core::new(&[], &[]);
    let mut saw = false;
    let s = run(
        &mut core,
        Some(&mut saw),
        &[LockDisplays, UnlockDisplays, LockCallbacks, UnlockCallbacks],
    );
    assert!(!saw);
    assert_eq!(s, state(false, 0, 0, 0));
}

#[test]
fn characterization_enabled_displays_are_counted_in_list_order() {
    let mut core = Core::new(&[2, 0, 3, 1], &[false, true, true, true]);
    let mut saw = false;
    let s = run(
        &mut core,
        Some(&mut saw),
        &[
            LockDisplays,
            Enabled(2),
            Enabled(0),
            Enabled(3),
            Enabled(1),
            UnlockDisplays,
            LockCallbacks,
            UnlockCallbacks,
        ],
    );
    assert!(saw);
    assert_eq!(s, state(true, 3, 0, 0));
}

#[test]
fn characterization_only_disabled_displays_are_managed_with_none_enabled() {
    let mut core = Core::new(&[1, 0], &[false, false]);
    let mut saw = false;
    let s = run(
        &mut core,
        Some(&mut saw),
        &[
            LockDisplays,
            Enabled(1),
            Enabled(0),
            UnlockDisplays,
            LockCallbacks,
            UnlockCallbacks,
        ],
    );
    assert!(saw);
    assert_eq!(s, state(true, 0, 0, 0));
}

#[test]
fn characterization_saw_display_is_sticky_after_the_last_display_goes() {
    let mut core = Core::new(&[0], &[true]);
    let mut saw = false;
    let s = run(
        &mut core,
        Some(&mut saw),
        &[
            LockDisplays,
            Enabled(0),
            UnlockDisplays,
            LockCallbacks,
            UnlockCallbacks,
        ],
    );
    assert!(saw);
    assert_eq!(s, state(true, 1, 0, 0));

    core.order.clear();
    let s = run(
        &mut core,
        Some(&mut saw),
        &[LockDisplays, UnlockDisplays, LockCallbacks, UnlockCallbacks],
    );
    assert!(saw);
    assert_eq!(s, state(true, 0, 0, 0));
}

#[test]
fn characterization_null_saw_display_is_not_written() {
    let mut core = Core::new(&[0, 1], &[true, false]);
    let s = run(
        &mut core,
        None,
        &[
            LockDisplays,
            Enabled(0),
            Enabled(1),
            UnlockDisplays,
            LockCallbacks,
            UnlockCallbacks,
        ],
    );
    assert_eq!(s, state(false, 1, 0, 0));
}

#[test]
fn characterization_invalid_data_skips_the_displays() {
    let mut core = Core::new(&[0, 1], &[true, true]);
    core.valid = false;
    core.draws = 2;
    core.rendereds = 1;
    let mut saw = false;
    let s = run(&mut core, Some(&mut saw), &[LockCallbacks, UnlockCallbacks]);
    assert!(!saw);
    assert_eq!(s, state(false, 0, 2, 1));

    // An earlier sighting is kept but not reported while the data is invalid.
    let mut saw = true;
    let s = run(&mut core, Some(&mut saw), &[LockCallbacks, UnlockCallbacks]);
    assert!(saw);
    assert_eq!(s, state(false, 0, 2, 1));
}

#[test]
fn characterization_callback_counts_are_read() {
    let mut core = Core::new(&[], &[]);
    core.draws = 3;
    core.rendereds = 4;
    let mut saw = true;
    let s = run(
        &mut core,
        Some(&mut saw),
        &[LockDisplays, UnlockDisplays, LockCallbacks, UnlockCallbacks],
    );
    assert!(saw);
    assert_eq!(s, state(true, 0, 3, 4));
}

/// The C, written as a model: the expected trace, state and `saw_display`.
fn model(core: &Core, saw: Option<bool>) -> (Vec<Event>, IdleFrameState, Option<bool>) {
    let mut events = Vec::new();
    let mut s = IdleFrameState::default();
    let mut saw = saw;
    if core.valid {
        events.push(LockDisplays);
        if !core.order.is_empty()
            && let Some(seen) = saw.as_mut()
        {
            *seen = true;
        }
        for &d in &core.order {
            events.push(Enabled(d));
            if core.enabled[d] {
                s.enabled_displays += 1;
            }
        }
        events.push(UnlockDisplays);
        s.display_managed = saw.unwrap_or(false);
    }
    events.extend([LockCallbacks, UnlockCallbacks]);
    s.draw_callbacks = core.draws;
    s.rendered_callbacks = core.rendereds;
    (events, s, saw)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn edge_any_core_matches_the_model(
        valid in any::<bool>(),
        order in Just((0..6).collect::<Vec<usize>>()).prop_shuffle(),
        count in 0usize..=6,
        enabled in prop::collection::vec(any::<bool>(), 6),
        draws in any::<usize>(),
        rendereds in any::<usize>(),
        saw in prop::option::of(any::<bool>()),
    ) {
        let mut core = Core::new(&order[..count], &enabled);
        core.valid = valid;
        core.draws = draws;
        core.rendereds = rendereds;
        let (events, want, want_saw) = model(&core, saw);
        let mut got_saw = saw;
        let got = query(&mut core, got_saw.as_mut());
        prop_assert_eq!(&core.events, &events);
        prop_assert_eq!(got, want);
        prop_assert_eq!(got_saw, want_saw);
        prop_assert!(!core.displays_locked && !core.callbacks_locked);
    }
}
