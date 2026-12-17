//! Tier 3: the Windows hotkey platform core against the original C
//! (`libobs/obs-windows-hotkeys.c.h` and its adapter, built as `oracle_*` by
//! obs-c-oracle).
//!
//! One test runs every scenario through both sides from the same clean host
//! and compares:
//! - the ordered step trace (the vocabulary is the one
//!   `windows_hotkeys_fake.rs` records);
//! - the boolean result (pressed, the platform init answer, a key or a
//!   virtual key);
//! - the key text a naming call left;
//! - the whole `vk_codes` table after the platform init;
//! - whether the platform was allocated and whether the caller's context is
//!   NULL after the free.
//!
//! The C's caller frees its dstr after the naming calls, and this side frees
//! its own after comparing, so neither cleanup is in the compared trace (the
//! `key_str` frees inside `add_combo_key()` are, on both sides).

#![cfg(windows)]

use obs_c_oracle::windows_hotkeys::{
    COMBINATION_EMPTY, COMBINATION_JOINS, COMBINATION_SKIPS_EMPTY, FROM_VIRTUAL_KEY, KEY_TO_STR_F,
    KEY_TO_STR_META_DEFAULT, KEY_TO_STR_META_TRANSLATION, KEY_TO_STR_MOUSE_FALLBACK,
    KEY_TO_STR_MOUSE_TRANSLATION, KEY_TO_STR_NONE, KEY_TO_STR_PAUSE_DEFAULT,
    KEY_TO_STR_PAUSE_TRANSLATION, KEY_TO_STR_SYSTEM_NAME, KEY_TO_STR_SYSTEM_NAME_EMPTY,
    KEY_TO_STR_SYSTEM_NAME_FAILS, KEY_TO_STR_VK_FALLBACK, PLATFORM_FREE_NULL,
    PLATFORM_INIT_AND_FREE, PRESSED_EITHER_WIN_LEFT, PRESSED_EITHER_WIN_NONE,
    PRESSED_EITHER_WIN_RIGHT, PRESSED_KEY_DOWN, PRESSED_KEY_OTHER_BIT, SCENARIO_COUNT,
    TO_VIRTUAL_KEY, TO_VIRTUAL_KEY_META, oracle_windows_hotkeys_platform_allocated,
    oracle_windows_hotkeys_platform_null_after_free, oracle_windows_hotkeys_result_bool,
    oracle_windows_hotkeys_result_text, oracle_windows_hotkeys_result_vk_code,
    oracle_windows_hotkeys_run, oracle_windows_hotkeys_trace_at, oracle_windows_hotkeys_trace_len,
};
use obs_hotkey::name_map::{OBS_KEY_A, OBS_KEY_MOUSE2};
use obs_hotkey::windows_hotkeys::{
    self as wh, KeyCombination, OBS_KEY_LAST_VALUE, OBS_KEY_NONE, VK_LWIN,
};
use obs_hotkey::windows_keys::{
    self as wk, INTERACT_ALT_KEY, INTERACT_CONTROL_KEY, OBS_KEY_F13, OBS_KEY_META, OBS_KEY_MOUSE1,
    OBS_KEY_PAUSE, OBS_KEY_SHIFT, OBS_KEY_VK_CANCEL,
};

use super::windows_hotkeys_fake::{Fake, FakeDstr};

/// The oracle keeps its host in statics, so its tests take turns even
/// though the test binary runs them in parallel.
static ORACLE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn oracle() -> std::sync::MutexGuard<'static, ()> {
    ORACLE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// One scenario's comparable outcome.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    trace: Vec<String>,
    result_bool: i32,
    result_text: String,
    vk_codes: Option<Vec<i32>>,
    platform_allocated: bool,
    platform_null_after_free: bool,
}

/// The scenario's `key_to_str` call, or `None` for the other scenarios.
fn named_key(scenario: i32) -> Option<i32> {
    match scenario {
        KEY_TO_STR_F => Some(OBS_KEY_F13),
        KEY_TO_STR_MOUSE_TRANSLATION => Some(OBS_KEY_MOUSE1),
        KEY_TO_STR_MOUSE_FALLBACK => Some(OBS_KEY_MOUSE2),
        KEY_TO_STR_PAUSE_TRANSLATION | KEY_TO_STR_PAUSE_DEFAULT => Some(OBS_KEY_PAUSE),
        KEY_TO_STR_META_TRANSLATION | KEY_TO_STR_META_DEFAULT => Some(OBS_KEY_META),
        KEY_TO_STR_SYSTEM_NAME | KEY_TO_STR_SYSTEM_NAME_FAILS | KEY_TO_STR_SYSTEM_NAME_EMPTY => {
            Some(OBS_KEY_A)
        }
        KEY_TO_STR_VK_FALLBACK => Some(OBS_KEY_VK_CANCEL),
        KEY_TO_STR_NONE => Some(OBS_KEY_NONE),
        _ => None,
    }
}

/// The scenario's combination, or `None` for the other scenarios.
fn combination(scenario: i32) -> Option<KeyCombination> {
    match scenario {
        COMBINATION_JOINS => Some(KeyCombination {
            modifiers: INTERACT_ALT_KEY | INTERACT_CONTROL_KEY,
            key: OBS_KEY_A,
        }),
        COMBINATION_SKIPS_EMPTY => Some(KeyCombination {
            modifiers: INTERACT_CONTROL_KEY,
            key: OBS_KEY_SHIFT,
        }),
        COMBINATION_EMPTY => Some(KeyCombination {
            modifiers: 0,
            key: OBS_KEY_NONE,
        }),
        _ => None,
    }
}

/// Run one scenario through the Rust core, configuring the fake the way the
/// oracle's `reset_host()` configures its own.
fn run_ours(scenario: i32) -> Outcome {
    let mut host = Fake::new();
    let mut result_bool = 0;
    let mut result_text = String::new();
    let mut vk_codes = None;
    let mut platform_allocated = false;
    let mut platform_null_after_free = false;

    if let Some(key) = named_key(scenario) {
        host.install_platform();
        if scenario == KEY_TO_STR_MOUSE_TRANSLATION {
            host.set_translation(OBS_KEY_MOUSE1, "Left click");
        }
        if scenario == KEY_TO_STR_PAUSE_TRANSLATION {
            host.set_translation(OBS_KEY_PAUSE, "Pausa");
        }
        if scenario == KEY_TO_STR_META_TRANSLATION {
            host.set_translation(OBS_KEY_META, "Win");
        }
        if scenario == KEY_TO_STR_SYSTEM_NAME_FAILS {
            host.key_name_text_succeeds = false;
        }
        if scenario == KEY_TO_STR_SYSTEM_NAME_EMPTY {
            host.key_name_text_empty = true;
        }
        let mut str = FakeDstr::default();
        wh::key_to_str(&mut host, key, &mut str);
        result_text = str.text();
    } else if let Some(combination) = combination(scenario) {
        host.install_platform();
        if scenario == COMBINATION_SKIPS_EMPTY {
            // Control's key name is empty, so its part is skipped.
            host.key_name_text_succeeds = false;
        }
        let mut str = FakeDstr::default();
        wh::key_combination_to_str(&mut host, combination, &mut str);
        result_text = str.text();
    } else {
        match scenario {
            PLATFORM_INIT_AND_FREE => {
                result_bool = i32::from(wh::platform_init(&mut host, 7));
                platform_allocated = host.platform_context.is_some();
                if platform_allocated {
                    vk_codes = Some(host.platform_table.clone());
                }
                wh::platform_free(&mut host, 7);
                platform_null_after_free = host.platform_context.is_none();
            }
            PLATFORM_FREE_NULL => {
                wh::platform_free(&mut host, 7);
                platform_null_after_free = host.platform_context.is_none();
            }
            PRESSED_EITHER_WIN_LEFT => {
                host.install_platform();
                host.left_win_down = true;
                result_bool = i32::from(wh::platform_is_pressed(&mut host, OBS_KEY_META));
            }
            PRESSED_EITHER_WIN_RIGHT => {
                host.install_platform();
                host.right_win_down = true;
                result_bool = i32::from(wh::platform_is_pressed(&mut host, OBS_KEY_META));
            }
            PRESSED_EITHER_WIN_NONE => {
                host.install_platform();
                result_bool = i32::from(wh::platform_is_pressed(&mut host, OBS_KEY_META));
            }
            PRESSED_KEY_DOWN => {
                host.install_platform();
                host.normal_key_state = i16::MIN;
                result_bool = i32::from(wh::platform_is_pressed(&mut host, OBS_KEY_A));
            }
            PRESSED_KEY_OTHER_BIT => {
                host.install_platform();
                host.normal_key_state = 1;
                result_bool = i32::from(wh::platform_is_pressed(&mut host, OBS_KEY_A));
            }
            FROM_VIRTUAL_KEY => {
                host.install_platform();
                result_bool = wh::key_from_virtual_key(&mut host, wk::virtual_key(OBS_KEY_A));
            }
            TO_VIRTUAL_KEY => {
                host.install_platform();
                result_bool = wh::key_to_virtual_key(&mut host, OBS_KEY_A);
            }
            TO_VIRTUAL_KEY_META => {
                host.install_platform();
                result_bool = wh::key_to_virtual_key(&mut host, OBS_KEY_META);
            }
            _ => {}
        }
    }

    Outcome {
        trace: host.trace,
        result_bool,
        result_text,
        vk_codes,
        platform_allocated,
        platform_null_after_free,
    }
}

/// Read the oracle's outcome for the scenario it just ran.
fn run_theirs(scenario: i32) -> Outcome {
    // SAFETY: the oracle owns its statics and the test binary is single
    // threaded per scenario; every pointer is valid until the next run.
    unsafe {
        oracle_windows_hotkeys_run(scenario);
        let trace = (0..oracle_windows_hotkeys_trace_len())
            .map(|index| {
                core::ffi::CStr::from_ptr(oracle_windows_hotkeys_trace_at(index))
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        let result_text = core::ffi::CStr::from_ptr(oracle_windows_hotkeys_result_text())
            .to_string_lossy()
            .into_owned();
        let vk_codes = (scenario == PLATFORM_INIT_AND_FREE
            && oracle_windows_hotkeys_platform_allocated() != 0)
            .then(|| {
                (0..OBS_KEY_LAST_VALUE)
                    .map(|key| {
                        oracle_windows_hotkeys_result_vk_code(i32::try_from(key).unwrap_or(0))
                    })
                    .collect()
            });
        Outcome {
            trace,
            result_bool: oracle_windows_hotkeys_result_bool(),
            result_text,
            vk_codes,
            platform_allocated: oracle_windows_hotkeys_platform_allocated() != 0,
            platform_null_after_free: oracle_windows_hotkeys_platform_null_after_free() != 0,
        }
    }
}

#[test]
fn every_scenario_matches_the_original_c() {
    let _oracle = oracle();
    let mut last_scenario = -1;
    for scenario in 0..SCENARIO_COUNT {
        last_scenario = scenario;
        let ours = run_ours(scenario);
        let theirs = run_theirs(scenario);
        assert_eq!(ours, theirs, "scenario {scenario} differs");
    }
    assert_eq!(last_scenario, SCENARIO_COUNT - 1);
}

#[test]
fn the_platform_init_fills_the_same_table_on_both_sides() {
    let _oracle = oracle();
    let ours = run_ours(PLATFORM_INIT_AND_FREE);
    let theirs = run_theirs(PLATFORM_INIT_AND_FREE);
    let ours = ours.vk_codes.expect("the Rust platform allocated");
    let theirs = theirs.vk_codes.expect("the C platform allocated");
    assert_eq!(ours.len(), OBS_KEY_LAST_VALUE);
    assert_eq!(ours, theirs);
    assert_eq!(
        ours[usize::try_from(OBS_KEY_A).unwrap()],
        wk::virtual_key(OBS_KEY_A)
    );
    // The table holds the raw conversion, and obs_windows_keys_virtual_key()
    // has no Meta arm, so Meta's entry is 0 like the C's.
    assert_eq!(
        ours[usize::try_from(OBS_KEY_META).unwrap()],
        wk::virtual_key(OBS_KEY_META)
    );
    // obs_key_to_virtual_key() is what special-cases Meta to VK_LWIN.
    let mut host = Fake::new();
    host.install_platform();
    assert_eq!(wh::key_to_virtual_key(&mut host, OBS_KEY_META), VK_LWIN);
}
