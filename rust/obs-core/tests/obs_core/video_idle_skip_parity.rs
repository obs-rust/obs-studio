//! Tier 2 layout and Tier 3 parity: the shim of
//! `obs_core::ffi::video_idle_skip` (and the safe core under it) against the
//! extracted `libobs/obs-video-idle-skip.c.h`, compiled as
//! `oracle_obs_video_can_skip_idle_render` (obs-c-oracle,
//! oracle/video_idle_skip.c).
//!
//! Every call runs the safe core, the shim and the C and compares the three
//! answers exactly. Runs: the layout of `struct obs_video_idle_skip_input` and
//! the field-by-field conversion into [`IdleSkipInput`]; the NULL answer; the
//! full boolean product (canvas mix and texture request included) over every counter at `0`, `1`, `2`, `usize::MAX - 1`
//! and `usize::MAX`; and a proptest over full-range booleans and counters.
//! No intentional differences.

use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};
use core::ptr;

use obs_c_oracle::video_idle_skip::{
    LAYOUT_NAMES, oracle_obs_video_can_skip_idle_render, oracle_video_idle_skip_layout,
};
use obs_core::ffi::video_idle_skip::{obs_video_can_skip_idle_render, obs_video_idle_skip_input};
use obs_core::video_idle_skip::{IdleSkipInput, can_skip_idle_render};
use proptest::prelude::*;

/// The C's answer to `LAYOUT_NAMES[which]`.
fn layout(name: &str) -> usize {
    let which = LAYOUT_NAMES
        .iter()
        .position(|&n| n == name)
        .unwrap_or_else(|| panic!("unknown layout entry {name}"));
    // SAFETY: no pointer argument; `which` is an index the C table defines.
    unsafe { oracle_video_idle_skip_layout(which) }
}

// ---------------------------------------------------------------------------
// Tier 2: layout and field conversion

#[test]
fn parity_layout() {
    assert_eq!(
        size_of::<obs_video_idle_skip_input>(),
        layout("sizeof(struct obs_video_idle_skip_input)")
    );
    assert_eq!(
        align_of::<obs_video_idle_skip_input>(),
        layout("alignof(struct obs_video_idle_skip_input)")
    );
    assert_eq!(
        offset_of!(obs_video_idle_skip_input, raw_active),
        layout("offsetof(struct obs_video_idle_skip_input, raw_active)")
    );
    assert_eq!(
        offset_of!(obs_video_idle_skip_input, gpu_active),
        layout("offsetof(struct obs_video_idle_skip_input, gpu_active)")
    );
    assert_eq!(
        offset_of!(obs_video_idle_skip_input, display_managed),
        layout("offsetof(struct obs_video_idle_skip_input, display_managed)")
    );
    assert_eq!(
        offset_of!(obs_video_idle_skip_input, enabled_displays),
        layout("offsetof(struct obs_video_idle_skip_input, enabled_displays)")
    );
    assert_eq!(
        offset_of!(obs_video_idle_skip_input, draw_callbacks),
        layout("offsetof(struct obs_video_idle_skip_input, draw_callbacks)")
    );
    assert_eq!(
        offset_of!(obs_video_idle_skip_input, rendered_callbacks),
        layout("offsetof(struct obs_video_idle_skip_input, rendered_callbacks)")
    );
    assert_eq!(
        offset_of!(obs_video_idle_skip_input, pending_frames),
        layout("offsetof(struct obs_video_idle_skip_input, pending_frames)")
    );
    assert_eq!(
        offset_of!(obs_video_idle_skip_input, encoder_only_mix),
        layout("offsetof(struct obs_video_idle_skip_input, encoder_only_mix)")
    );
    assert_eq!(
        offset_of!(obs_video_idle_skip_input, canvas_mix),
        layout("offsetof(struct obs_video_idle_skip_input, canvas_mix)")
    );
    assert_eq!(
        offset_of!(obs_video_idle_skip_input, texture_requested),
        layout("offsetof(struct obs_video_idle_skip_input, texture_requested)")
    );
    assert_eq!(LAYOUT_NAMES.len(), 12);
    // SAFETY: out-of-range index, explicitly defined by the oracle.
    assert_eq!(
        unsafe { oracle_video_idle_skip_layout(LAYOUT_NAMES.len()) },
        usize::MAX
    );
}

#[test]
fn fields_convert_in_declaration_order() {
    let raw = obs_video_idle_skip_input {
        raw_active: true,
        gpu_active: false,
        display_managed: true,
        enabled_displays: 11,
        draw_callbacks: 22,
        rendered_callbacks: 33,
        pending_frames: 44,
        encoder_only_mix: true,
        canvas_mix: false,
        texture_requested: true,
    };
    assert_eq!(
        IdleSkipInput::from(raw),
        IdleSkipInput {
            raw_active: true,
            gpu_active: false,
            display_managed: true,
            enabled_displays: 11,
            draw_callbacks: 22,
            rendered_callbacks: 33,
            pending_frames: 44,
            encoder_only_mix: true,
            canvas_mix: false,
            texture_requested: true,
        }
    );
}

// ---------------------------------------------------------------------------
// Tier 3: one call on all three sides

fn check(input: obs_video_idle_skip_input) {
    // Run the safe core first: in the RED skeleton its panic stays in the
    // test thread instead of unwinding across the FFI shim.
    let core = can_skip_idle_render(&input.into());
    // SAFETY: `input` is a readable `#[repr(C)]` mirror of the struct the C
    // reads; the oracle only reads it during the call.
    let c = unsafe { oracle_obs_video_can_skip_idle_render((&raw const input).cast::<c_void>()) };
    // SAFETY: the pointer is readable for the call; the shim copies it.
    let shim = unsafe { obs_video_can_skip_idle_render(&raw const input) };
    assert_eq!(shim, c, "shim vs C: {input:?}");
    assert_eq!(core, c, "core vs C: {input:?}");
}

#[test]
fn parity_null_is_false() {
    // SAFETY: NULL is explicitly defined by the C predicate and the shim.
    let c = unsafe { oracle_obs_video_can_skip_idle_render(ptr::null()) };
    // SAFETY: as above.
    let shim = unsafe { obs_video_can_skip_idle_render(ptr::null()) };
    assert!(!c);
    assert_eq!(shim, c);
}

#[test]
fn parity_full_boolean_and_counter_product() {
    const COUNTS: [usize; 5] = [0, 1, 2, usize::MAX - 1, usize::MAX];
    for bits in 0..64_u8 {
        for enabled_displays in COUNTS {
            for draw_callbacks in COUNTS {
                for rendered_callbacks in COUNTS {
                    for pending_frames in COUNTS {
                        check(obs_video_idle_skip_input {
                            raw_active: bits & 1 != 0,
                            gpu_active: bits & 2 != 0,
                            display_managed: bits & 4 != 0,
                            encoder_only_mix: bits & 8 != 0,
                            canvas_mix: bits & 16 != 0,
                            texture_requested: bits & 32 != 0,
                            enabled_displays,
                            draw_callbacks,
                            rendered_callbacks,
                            pending_frames,
                        });
                    }
                }
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(1024)))]

    #[test]
    fn parity_full_range(
        raw_active in any::<bool>(),
        gpu_active in any::<bool>(),
        display_managed in any::<bool>(),
        enabled_displays in prop_oneof![Just(0usize), Just(1), any::<usize>()],
        draw_callbacks in any::<usize>(),
        rendered_callbacks in any::<usize>(),
        pending_frames in prop_oneof![Just(0usize), Just(1), any::<usize>()],
        encoder_only_mix in any::<bool>(),
        canvas_mix in any::<bool>(),
        texture_requested in any::<bool>(),
    ) {
        check(obs_video_idle_skip_input {
            raw_active,
            gpu_active,
            display_managed,
            enabled_displays,
            draw_callbacks,
            rendered_callbacks,
            pending_frames,
            encoder_only_mix,
            canvas_mix,
            texture_requested,
        });
    }
}
