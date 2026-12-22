//! Tier 2 layout and Tier 3 parity: the original extracted
//! `obs_video_query_idle_frame_state()` versus the shim on one recording
//! fixture core (oracle/video_query_idle_frame_state.c), through the
//! real-named adapters, lock recorders and an `obs_display_enabled()`
//! recorder (#7439).
//!
//! Tier 2: the `#[repr(C)]` mirror of `struct obs_video_idle_frame_state`
//! against the C's size, alignment and offsets.
//!
//! Tier 3 compares the trace of every lock, unlock and enabled read (with
//! marks for a nested lock, a stray unlock, or an enabled read outside
//! `displays_mutex`), the returned state, `*saw_display` after the call and
//! the untouched bytes of the core and displays. Cores: valid or not; zero to
//! four displays in every link order and enabled set; `saw_display` false,
//! true or NULL; callback counts.
//!
//! Excluded: a NULL core and a cyclic display list (outside the C's domain).
//! No intentional differences. Mutants show the probe catches each broken
//! step.
use core::ffi::{CStr, c_void};
use obs_c_oracle::video_query_idle_frame_state::{
    DISPLAYS, LAYOUT_NAMES, QiCase, QiResult, QiState, QueryFn, SAW_NULL,
    oracle_video_query_idle_frame_state_adapters, oracle_video_query_idle_frame_state_layout,
    oracle_video_query_idle_frame_state_original, oracle_video_query_idle_frame_state_probe,
};
use obs_core::ffi::video_query_idle_frame_state::{
    obs_video_idle_frame_state, obs_video_query_idle_frame_state,
};
use proptest::prelude::*;

unsafe extern "C" {
    fn obs_video_query_idle_frame_state_valid() -> bool;
    fn obs_video_query_idle_frame_state_displays_lock();
    fn obs_video_query_idle_frame_state_displays_unlock();
    fn obs_video_query_idle_frame_state_first_display() -> *mut c_void;
    fn obs_video_query_idle_frame_state_next_display(display: *const c_void) -> *mut c_void;
    fn obs_video_query_idle_frame_state_display_enabled(display: *mut c_void) -> bool;
    fn obs_video_query_idle_frame_state_callbacks_lock();
    fn obs_video_query_idle_frame_state_callbacks_unlock();
    fn obs_video_query_idle_frame_state_draw_callbacks() -> usize;
    fn obs_video_query_idle_frame_state_rendered_callbacks() -> usize;
}

fn layout(name: &str) -> usize {
    let which = LAYOUT_NAMES
        .iter()
        .position(|n| *n == name)
        .unwrap_or_else(|| panic!("unknown layout entry {name}"));
    // SAFETY: a pure query of compile-time constants.
    unsafe { oracle_video_query_idle_frame_state_layout(which) }
}

fn from_shim(s: obs_video_idle_frame_state) -> QiState {
    QiState {
        display_managed: s.display_managed,
        enabled_displays: s.enabled_displays,
        draw_callbacks: s.draw_callbacks,
        rendered_callbacks: s.rendered_callbacks,
    }
}

/// The shim as a probe candidate: the same by-value C ABI, converted field
/// by field into the oracle's mirror.
unsafe extern "C" fn shim(saw_display: *mut bool) -> QiState {
    // SAFETY: called only by the probe with its armed fixture and a valid or
    // NULL `saw_display`.
    from_shim(unsafe { obs_video_query_idle_frame_state(saw_display) })
}

fn probe(candidate: QueryFn, case: &QiCase) -> u32 {
    // SAFETY: the oracle owns the fixture every adapter reaches; the case
    // outlives the call.
    unsafe { oracle_video_query_idle_frame_state_probe(candidate, case) }
}

/// The original's trace, state and `saw_display` code.
fn original(case: &QiCase) -> (String, QiState, u8) {
    let mut out = QiResult::default();
    // SAFETY: the oracle writes one result for the case.
    unsafe { oracle_video_query_idle_frame_state_original(case, &mut out) };
    assert!(out.untouched);
    // SAFETY: NUL-terminated by the oracle.
    let trace = unsafe { CStr::from_ptr(out.trace.as_ptr()) }
        .to_str()
        .unwrap()
        .to_owned();
    (trace, out.state, out.saw)
}

fn case(valid: bool, order: &[u8], enabled: u8, saw: u8, draws: u32, rendereds: u32) -> QiCase {
    let mut c = QiCase {
        valid,
        count: u8::try_from(order.len()).unwrap(),
        enabled,
        saw,
        draw_callbacks: draws,
        rendered_callbacks: rendereds,
        ..QiCase::default()
    };
    c.order[..order.len()].copy_from_slice(order);
    c
}

fn state(managed: bool, enabled: usize, draws: usize, rendereds: usize) -> QiState {
    QiState {
        display_managed: managed,
        enabled_displays: enabled,
        draw_callbacks: draws,
        rendered_callbacks: rendereds,
    }
}

// ---------------------------------------------------------------------------
// Tier 2: layout

#[test]
fn parity_layout() {
    assert_eq!(
        size_of::<obs_video_idle_frame_state>(),
        layout("sizeof(struct obs_video_idle_frame_state)")
    );
    assert_eq!(
        align_of::<obs_video_idle_frame_state>(),
        layout("alignof(struct obs_video_idle_frame_state)")
    );
    assert_eq!(
        core::mem::offset_of!(obs_video_idle_frame_state, display_managed),
        layout("offsetof(struct obs_video_idle_frame_state, display_managed)")
    );
    assert_eq!(
        core::mem::offset_of!(obs_video_idle_frame_state, enabled_displays),
        layout("offsetof(struct obs_video_idle_frame_state, enabled_displays)")
    );
    assert_eq!(
        core::mem::offset_of!(obs_video_idle_frame_state, draw_callbacks),
        layout("offsetof(struct obs_video_idle_frame_state, draw_callbacks)")
    );
    assert_eq!(
        core::mem::offset_of!(obs_video_idle_frame_state, rendered_callbacks),
        layout("offsetof(struct obs_video_idle_frame_state, rendered_callbacks)")
    );
    assert_eq!(
        size_of::<QiState>(),
        size_of::<obs_video_idle_frame_state>()
    );
    assert_eq!(
        // SAFETY: a pure query of compile-time constants.
        unsafe { oracle_video_query_idle_frame_state_layout(LAYOUT_NAMES.len()) },
        usize::MAX
    );
}

// ---------------------------------------------------------------------------
// Tier 3: the original on the fixture, then the shim against it

#[test]
fn real_header_adapters() {
    // SAFETY: the oracle checks the adapters on its own fixture.
    assert!(unsafe { oracle_video_query_idle_frame_state_adapters() });
}

#[test]
fn original_matches_the_characterization() {
    assert_eq!(
        original(&case(true, &[], 0, 0, 0, 0)),
        ("DdCc".to_owned(), state(false, 0, 0, 0), 0)
    );
    // Displays 2, 0, 3, 1 linked; 0, 2 and 3 enabled.
    assert_eq!(
        original(&case(true, &[2, 0, 3, 1], 0b1101, 0, 0, 0)),
        ("De2e0e3e1dCc".to_owned(), state(true, 3, 0, 0), 1)
    );
    assert_eq!(
        original(&case(true, &[1, 0], 0, 0, 0, 0)),
        ("De1e0dCc".to_owned(), state(true, 0, 0, 0), 1)
    );
    // Sticky: no display now, but one was seen before.
    assert_eq!(
        original(&case(true, &[], 0, 1, 0, 0)),
        ("DdCc".to_owned(), state(true, 0, 0, 0), 1)
    );
    assert_eq!(
        original(&case(true, &[0, 1], 0b01, SAW_NULL, 0, 0)),
        ("De0e1dCc".to_owned(), state(false, 1, 0, 0), SAW_NULL)
    );
    assert_eq!(
        original(&case(false, &[0, 1], 0b11, 0, 2, 1)),
        ("Cc".to_owned(), state(false, 0, 2, 1), 0)
    );
    assert_eq!(
        original(&case(false, &[0, 1], 0b11, 1, 2, 1)),
        ("Cc".to_owned(), state(false, 0, 2, 1), 1)
    );
    assert_eq!(
        original(&case(true, &[], 0, 1, 3, 4)),
        ("DdCc".to_owned(), state(true, 0, 3, 4), 1)
    );
}

/// Every link order of every subset of the four displays, in a fixed order.
fn orders() -> Vec<Vec<u8>> {
    fn extend(prefix: &mut Vec<u8>, out: &mut Vec<Vec<u8>>) {
        out.push(prefix.clone());
        for d in 0..u8::try_from(DISPLAYS).unwrap() {
            if !prefix.contains(&d) {
                prefix.push(d);
                extend(prefix, out);
                prefix.pop();
            }
        }
    }
    let mut out = Vec::new();
    extend(&mut Vec::new(), &mut out);
    out
}

/// Valid or not, `saw_display` false/true/NULL, and two count pairs.
fn shapes() -> Vec<QiCase> {
    let mut out = Vec::new();
    for valid in [true, false] {
        for saw in [0, 1, SAW_NULL] {
            for (draws, rendereds) in [(0, 0), (2, 5)] {
                out.push(case(valid, &[], 0, saw, draws, rendereds));
            }
        }
    }
    out
}

#[test]
fn characterized_edges() {
    // 65 link orders, three enabled sets, twelve shapes: about 2,300 runs.
    for order in orders() {
        for enabled in [0b0000, 0b0101, 0b1111] {
            for shape in shapes() {
                let mut c = shape;
                c.count = u8::try_from(order.len()).unwrap();
                c.order[..order.len()].copy_from_slice(&order);
                c.enabled = enabled;
                assert_eq!(probe(shim, &c), 0, "{c:?}");
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn any_case_matches_c(
        valid in any::<bool>(),
        order in Just((0..4u8).collect::<Vec<u8>>()).prop_shuffle(),
        count in 0usize..=DISPLAYS,
        enabled in 0u8..16,
        saw in 0u8..=SAW_NULL,
        draws in any::<u32>(),
        rendereds in any::<u32>(),
    ) {
        let c = case(valid, &order[..count], enabled, saw, draws, rendereds);
        prop_assert_eq!(probe(shim, &c), 0);
    }
}

// ---------------------------------------------------------------------------
// mutants, over the same adapters

/// The original's steps, with switches for each broken contract.
#[derive(Clone, Copy, Default)]
struct Breaks {
    no_valid_check: bool,
    clear_saw: bool,
    nested: bool,
    count_all: bool,
    managed_by_enabled: bool,
    stop_at_disabled: bool,
    swap_counts: bool,
    displays_unlocked: bool,
}

/// # Safety
/// The probe's armed fixture; `saw` valid or NULL.
unsafe fn run(saw: *mut bool, b: Breaks) -> QiState {
    let mut s = QiState::default();
    // SAFETY: the caller's fixture; each adapter is used as the original
    // uses the fields it reads.
    unsafe {
        if b.no_valid_check || obs_video_query_idle_frame_state_valid() {
            if !b.displays_unlocked {
                obs_video_query_idle_frame_state_displays_lock();
            }
            let mut display = obs_video_query_idle_frame_state_first_display();
            if !saw.is_null() {
                if !display.is_null() {
                    *saw = true;
                } else if b.clear_saw {
                    *saw = false;
                }
            }
            while !display.is_null() {
                if obs_video_query_idle_frame_state_display_enabled(display) || b.count_all {
                    s.enabled_displays += 1;
                } else if b.stop_at_disabled {
                    break;
                }
                display = obs_video_query_idle_frame_state_next_display(display);
            }
            if !b.nested && !b.displays_unlocked {
                obs_video_query_idle_frame_state_displays_unlock();
            }
            s.display_managed = if b.managed_by_enabled {
                s.enabled_displays > 0
            } else {
                !saw.is_null() && *saw
            };
        }
        obs_video_query_idle_frame_state_callbacks_lock();
        let draws = obs_video_query_idle_frame_state_draw_callbacks();
        let rendereds = obs_video_query_idle_frame_state_rendered_callbacks();
        (s.draw_callbacks, s.rendered_callbacks) = if b.swap_counts {
            (rendereds, draws)
        } else {
            (draws, rendereds)
        };
        obs_video_query_idle_frame_state_callbacks_unlock();
        if b.nested && (b.no_valid_check || obs_video_query_idle_frame_state_valid()) {
            obs_video_query_idle_frame_state_displays_unlock();
        }
    }
    s
}

macro_rules! mutant {
    ($name:ident, $field:ident) => {
        unsafe extern "C" fn $name(saw: *mut bool) -> QiState {
            // SAFETY: called only by the probe with its armed fixture.
            unsafe {
                run(
                    saw,
                    Breaks {
                        $field: true,
                        ..Breaks::default()
                    },
                )
            }
        }
    };
}

unsafe extern "C" fn unbroken(saw: *mut bool) -> QiState {
    // SAFETY: called only by the probe with its armed fixture.
    unsafe { run(saw, Breaks::default()) }
}
mutant!(no_valid_check, no_valid_check);
mutant!(clear_saw, clear_saw);
mutant!(nested, nested);
mutant!(count_all, count_all);
mutant!(managed_by_enabled, managed_by_enabled);
mutant!(stop_at_disabled, stop_at_disabled);
mutant!(swap_counts, swap_counts);
mutant!(displays_unlocked, displays_unlocked);

#[test]
fn mutants_are_caught() {
    let sweep = |candidate: QueryFn| {
        let mut diff = 0;
        for order in orders().into_iter().filter(|o| o.len() <= 2) {
            for enabled in [0b0000, 0b0101, 0b1111] {
                for shape in shapes() {
                    let mut c = shape;
                    c.count = u8::try_from(order.len()).unwrap();
                    c.order[..order.len()].copy_from_slice(&order);
                    c.enabled = enabled;
                    diff |= probe(candidate, &c);
                }
            }
        }
        diff
    };
    // The unbroken model of the steps passes the same sweep.
    assert_eq!(sweep(unbroken), 0);
    for (name, mutant) in [
        ("no_valid_check", no_valid_check as QueryFn),
        ("clear_saw", clear_saw),
        ("nested", nested),
        ("count_all", count_all),
        ("managed_by_enabled", managed_by_enabled),
        ("stop_at_disabled", stop_at_disabled),
        ("swap_counts", swap_counts),
        ("displays_unlocked", displays_unlocked),
    ] {
        assert_ne!(sweep(mutant), 0, "{name} survived");
    }
}
