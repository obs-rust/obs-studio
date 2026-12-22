//! Tier 1: the safe core of `libobs/obs-video-idle-skip.c.h` (#7288), the
//! ports of the C predicate tests in `test_video_idle_render_skip.c`, plus the
//! NULL answer of its C ABI shim.
//!
//! Compared: NULL is false; an idle display-managed state skips; every guard
//! forces rendering; an encoder-only mix skips without a display lifecycle
//! unless a guard holds; a headless caller always renders; a canvas mix
//! (#7455) under an enabled display skips until a draw asks for it; and the full
//! boolean product over both booleans and `0`/`1`/`usize::MAX` counts matches
//! the C rule. No intentional differences.

use obs_core::ffi::video_idle_skip::obs_video_can_skip_idle_render;
use obs_core::video_idle_skip::{IdleSkipInput, can_skip_idle_render};

/// The all-idle display-managed state: no raw/GPU activity, callbacks or
/// pending frames, and no enabled display.
fn idle_input() -> IdleSkipInput {
    IdleSkipInput {
        raw_active: false,
        gpu_active: false,
        display_managed: true,
        enabled_displays: 0,
        draw_callbacks: 0,
        rendered_callbacks: 0,
        pending_frames: 0,
        encoder_only_mix: false,
        canvas_mix: false,
        texture_requested: false,
    }
}

/// The C rule, written independently of the port.
fn expected(input: &IdleSkipInput) -> bool {
    if input.raw_active || input.gpu_active {
        return false;
    }
    if input.draw_callbacks > 0 || input.rendered_callbacks > 0 {
        return false;
    }
    if input.pending_frames > 0 {
        return false;
    }
    if input.encoder_only_mix {
        return true;
    }
    if !input.display_managed {
        return false;
    }
    if input.enabled_displays == 0 {
        return true;
    }
    input.canvas_mix && !input.texture_requested
}

#[test]
fn null_input_and_idle_state() {
    // SAFETY: NULL is explicitly defined by the C predicate.
    assert!(!unsafe { obs_video_can_skip_idle_render(core::ptr::null()) });
    assert!(can_skip_idle_render(&idle_input()));
}

#[test]
fn each_guard_forces_render() {
    type Change = fn(&mut IdleSkipInput);
    let cases: [(&str, Change); 11] = [
        ("raw_active", |i| i.raw_active = true),
        ("gpu_active", |i| i.gpu_active = true),
        ("enabled_displays 1", |i| i.enabled_displays = 1),
        ("enabled_displays 2", |i| i.enabled_displays = 2),
        ("enabled_displays MAX", |i| i.enabled_displays = usize::MAX),
        ("draw_callbacks 1", |i| i.draw_callbacks = 1),
        ("draw_callbacks MAX", |i| i.draw_callbacks = usize::MAX),
        ("rendered_callbacks 1", |i| {
            i.rendered_callbacks = 1;
        }),
        ("rendered_callbacks MAX", |i| {
            i.rendered_callbacks = usize::MAX;
        }),
        ("pending_frames 1", |i| i.pending_frames = 1),
        ("pending_frames MAX", |i| i.pending_frames = usize::MAX),
    ];
    for (name, change) in cases {
        let mut input = idle_input();
        change(&mut input);
        assert!(!can_skip_idle_render(&input), "{name}");
    }
}

#[test]
fn headless_and_encoder_only() {
    let mut headless = idle_input();
    headless.display_managed = false;
    assert!(!can_skip_idle_render(&headless), "headless");

    let mut encoder_only = idle_input();
    encoder_only.display_managed = false;
    encoder_only.enabled_displays = 2;
    encoder_only.encoder_only_mix = true;
    assert!(can_skip_idle_render(&encoder_only), "encoder-only");

    type Change = fn(&mut IdleSkipInput);
    let guards: [(&str, Change); 5] = [
        ("raw_active", |i| i.raw_active = true),
        ("gpu_active", |i| i.gpu_active = true),
        ("draw_callbacks", |i| i.draw_callbacks = 1),
        ("rendered_callbacks", |i| i.rendered_callbacks = 1),
        ("pending_frames", |i| i.pending_frames = 1),
    ];
    for (name, change) in guards {
        let mut input = encoder_only;
        change(&mut input);
        assert!(!can_skip_idle_render(&input), "encoder-only with {name}");
    }
}

/// #7455: a companion canvas whose dock is hidden. The main preview stays
/// enabled, nothing draws the canvas's texture and no output is attached,
/// so its mix skips; a draw, an output or a main callback brings it back.
#[test]
fn canvas_mix_renders_only_while_something_draws_it() {
    let hidden_dock = IdleSkipInput {
        enabled_displays: 1,
        canvas_mix: true,
        texture_requested: false,
        ..idle_input()
    };
    assert!(can_skip_idle_render(&hidden_dock), "hidden companion dock");

    let mut main = hidden_dock;
    main.canvas_mix = false;
    assert!(
        !can_skip_idle_render(&main),
        "main mix under an enabled display"
    );

    let mut headless = hidden_dock;
    headless.display_managed = false;
    assert!(!can_skip_idle_render(&headless), "headless canvas mix");

    type Change = fn(&mut IdleSkipInput);
    let guards: [(&str, Change); 6] = [
        ("texture_requested", |i| i.texture_requested = true),
        ("raw_active", |i| i.raw_active = true),
        ("gpu_active", |i| i.gpu_active = true),
        ("draw_callbacks", |i| i.draw_callbacks = 1),
        ("rendered_callbacks", |i| i.rendered_callbacks = 1),
        ("pending_frames", |i| i.pending_frames = 1),
    ];
    for (name, change) in guards {
        let mut input = hidden_dock;
        change(&mut input);
        assert!(!can_skip_idle_render(&input), "hidden dock with {name}");
    }

    // No display enabled at all: every mix skips, asked for or not.
    let mut minimized = hidden_dock;
    minimized.enabled_displays = 0;
    minimized.texture_requested = true;
    assert!(can_skip_idle_render(&minimized), "all displays disabled");
}

#[test]
fn full_boolean_and_counter_product_matches_the_rule() {
    const COUNTS: [usize; 3] = [0, 1, usize::MAX];
    for raw_active in [false, true] {
        for gpu_active in [false, true] {
            for display_managed in [false, true] {
                for encoder_only_mix in [false, true] {
                    for enabled_displays in COUNTS {
                        for draw_callbacks in COUNTS {
                            for rendered_callbacks in COUNTS {
                                for pending_frames in COUNTS {
                                    for canvas in 0..4_u8 {
                                        let input = IdleSkipInput {
                                            raw_active,
                                            gpu_active,
                                            display_managed,
                                            enabled_displays,
                                            draw_callbacks,
                                            rendered_callbacks,
                                            pending_frames,
                                            encoder_only_mix,
                                            canvas_mix: canvas & 1 != 0,
                                            texture_requested: canvas & 2 != 0,
                                        };
                                        assert_eq!(
                                            can_skip_idle_render(&input),
                                            expected(&input),
                                            "{input:?}"
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
