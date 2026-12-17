//! Tier 1: the Windows hotkey platform core (`obs_hotkey::windows_hotkeys`)
//! over the fake host of `windows_hotkeys_fake.rs`. Each test drives one
//! branch of the C (`libobs/obs-windows-hotkeys.c.h`) and asserts both the
//! text it leaves and the ordered steps it asked for; the parity test in
//! `windows_hotkeys_parity.rs` runs the same scenarios through the original
//! C oracle and compares the traces.
//!
//! Expected step names are built with `format!` from the key constants, so
//! the tests pin the order and the arguments without spelling out the
//! enum's numbers.

use obs_hotkey::name_map::{OBS_KEY_A, OBS_KEY_MOUSE2};
use obs_hotkey::windows_hotkeys::{
    self as wh, KeyCombination, OBS_KEY_LAST_VALUE, OBS_KEY_NONE, OBS_KEY_PAUSE, VK_LWIN,
};
use obs_hotkey::windows_keys::{
    self as wk, INTERACT_ALT_KEY, INTERACT_CONTROL_KEY, OBS_KEY_ALT, OBS_KEY_F13, OBS_KEY_META,
    OBS_KEY_MOUSE1, OBS_KEY_SHIFT, OBS_KEY_VK_CANCEL,
};

use super::windows_hotkeys_fake::{Fake, FakeDstr};

fn key_str(host: &mut Fake, key: i32) -> FakeDstr {
    let mut str = FakeDstr::default();
    wh::key_to_str(host, key, &mut str);
    str
}

/// The `name:` step of `key`, as the fake records it.
fn name_event(key: i32) -> String {
    let (route, number) = match wk::name(key) {
        wk::Name::None => (0, 0),
        wk::Name::F(number) => (1, number),
        wk::Name::Mouse(number) => (2, number),
        wk::Name::Pause => (3, 0),
        wk::Name::Meta => (4, 0),
        wk::Name::System => (5, 0),
    };
    format!("name:{key}:{route}:{number}")
}

/// The scan code `key` reaches through `map_virtual_key()`, which the fake
/// answers with `vk + 1`.
fn scan_code_of(key: i32) -> u32 {
    let vk = wk::virtual_key(key);
    wk::scan_code(vk, vk.cast_unsigned().wrapping_add(1))
}

#[test]
fn none_names_nothing() {
    let mut host = Fake::new();
    let str = key_str(&mut host, OBS_KEY_NONE);
    assert_eq!(str.text(), "");
    assert_eq!(host.trace, [name_event(OBS_KEY_NONE)]);
}

#[test]
fn f_key_printfs_its_number() {
    let mut host = Fake::new();
    let str = key_str(&mut host, OBS_KEY_F13);
    assert_eq!(str.text(), "F13");
    assert_eq!(
        host.trace,
        [name_event(OBS_KEY_F13), "dstr_printf:F13".to_owned()]
    );
}

#[test]
fn mouse_key_without_translation_printfs_its_number() {
    let mut host = Fake::new();
    let str = key_str(&mut host, OBS_KEY_MOUSE2);
    assert_eq!(str.text(), "Mouse 2");
    assert_eq!(
        host.trace,
        [name_event(OBS_KEY_MOUSE2), "dstr_printf:Mouse 2".to_owned()]
    );
}

#[test]
fn mouse_key_copies_its_stored_translation() {
    let mut host = Fake::new();
    host.set_translation(OBS_KEY_MOUSE1, "Left click");
    let str = key_str(&mut host, OBS_KEY_MOUSE1);
    assert_eq!(str.text(), "Left click");
    assert_eq!(
        host.trace,
        [
            name_event(OBS_KEY_MOUSE1),
            "dstr_copy:Left click".to_owned()
        ]
    );
}

#[test]
fn pause_uses_its_translation_default() {
    let mut host = Fake::new();
    let str = key_str(&mut host, OBS_KEY_PAUSE);
    assert_eq!(str.text(), "Pause");
    assert_eq!(
        host.trace,
        [
            name_event(OBS_KEY_PAUSE),
            format!("get_hotkey_translation:{OBS_KEY_PAUSE}:Pause:Pause"),
            "dstr_copy:Pause".to_owned(),
        ]
    );
}

#[test]
fn pause_uses_a_stored_translation() {
    let mut host = Fake::new();
    host.set_translation(OBS_KEY_PAUSE, "Pausa");
    let str = key_str(&mut host, OBS_KEY_PAUSE);
    assert_eq!(str.text(), "Pausa");
    assert_eq!(
        host.trace,
        [
            name_event(OBS_KEY_PAUSE),
            format!("get_hotkey_translation:{OBS_KEY_PAUSE}:Pause:Pausa"),
            "dstr_copy:Pausa".to_owned(),
        ]
    );
}

#[test]
fn meta_uses_the_windows_translation_default() {
    let mut host = Fake::new();
    let str = key_str(&mut host, OBS_KEY_META);
    assert_eq!(str.text(), "Windows");
    assert_eq!(
        host.trace,
        [
            name_event(OBS_KEY_META),
            format!("get_hotkey_translation:{OBS_KEY_META}:Windows:Windows"),
            "dstr_copy:Windows".to_owned(),
        ]
    );
}

#[test]
fn meta_uses_a_stored_translation() {
    let mut host = Fake::new();
    host.set_translation(OBS_KEY_META, "Win");
    let str = key_str(&mut host, OBS_KEY_META);
    assert_eq!(str.text(), "Win");
    assert_eq!(
        host.trace,
        [
            name_event(OBS_KEY_META),
            format!("get_hotkey_translation:{OBS_KEY_META}:Windows:Win"),
            "dstr_copy:Win".to_owned(),
        ]
    );
}

#[test]
fn system_key_names_itself_through_win32() {
    let mut host = Fake::new();
    host.install_platform();
    let vk = wk::virtual_key(OBS_KEY_A);
    let scan = scan_code_of(OBS_KEY_A);
    let str = key_str(&mut host, OBS_KEY_A);
    assert_eq!(str.text(), format!("name-{scan}"));
    assert_eq!(
        host.trace,
        [
            name_event(OBS_KEY_A),
            format!("to_virtual_key:{OBS_KEY_A}:{vk}"),
            format!("map_virtual_key:{vk}:0"),
            format!("scan_code:{vk}:{}:{scan}", vk + 1),
            format!("system_name:{OBS_KEY_A}:{scan}:1"),
            format!("get_key_name_text_w:{scan}"),
            format!("dstr_from_wcs:name-{scan}"),
        ]
    );
    assert_eq!(host.vk_codes_calls, 1);
}

#[test]
fn system_key_falls_back_to_the_key_name_when_win32_fails() {
    let mut host = Fake::new();
    host.install_platform();
    host.key_name_text_succeeds = false;
    let vk = wk::virtual_key(OBS_KEY_A);
    let scan = scan_code_of(OBS_KEY_A);
    let str = key_str(&mut host, OBS_KEY_A);
    assert_eq!(str.text(), format!("key-name-{OBS_KEY_A}"));
    assert_eq!(
        host.trace,
        [
            name_event(OBS_KEY_A),
            format!("to_virtual_key:{OBS_KEY_A}:{vk}"),
            format!("map_virtual_key:{vk}:0"),
            format!("scan_code:{vk}:{}:{scan}", vk + 1),
            format!("system_name:{OBS_KEY_A}:{scan}:1"),
            format!("get_key_name_text_w:{scan}"),
            format!("key_to_name:{OBS_KEY_A}:key-name-{OBS_KEY_A}"),
            format!("dstr_copy:key-name-{OBS_KEY_A}"),
        ]
    );
}

#[test]
fn system_key_with_an_empty_win32_name_keeps_it_and_does_not_fall_back() {
    let mut host = Fake::new();
    host.install_platform();
    host.key_name_text_empty = true;
    let str = key_str(&mut host, OBS_KEY_A);
    assert_eq!(str.text(), "");
    assert_eq!(
        host.trace.last().map(String::as_str),
        Some("dstr_from_wcs:")
    );
    assert_eq!(host.count_prefix("key_to_name:"), 0);
}

#[test]
fn a_vk_key_falls_back_to_its_key_name_without_asking_win32() {
    let mut host = Fake::new();
    host.install_platform();
    // OBS_KEY_VK_* keys fail the system-name gate, so GetKeyNameTextW() is
    // never asked and obs_key_to_name() is copied instead.
    let vk = wk::virtual_key(OBS_KEY_VK_CANCEL);
    let scan = scan_code_of(OBS_KEY_VK_CANCEL);
    let str = key_str(&mut host, OBS_KEY_VK_CANCEL);
    assert_eq!(str.text(), format!("key-name-{OBS_KEY_VK_CANCEL}"));
    assert_eq!(
        host.trace,
        [
            name_event(OBS_KEY_VK_CANCEL),
            format!("to_virtual_key:{OBS_KEY_VK_CANCEL}:{vk}"),
            format!("map_virtual_key:{vk}:0"),
            format!("scan_code:{vk}:{}:{scan}", vk + 1),
            format!("system_name:{OBS_KEY_VK_CANCEL}:{scan}:0"),
            format!("key_to_name:{OBS_KEY_VK_CANCEL}:key-name-{OBS_KEY_VK_CANCEL}"),
            format!("dstr_copy:key-name-{OBS_KEY_VK_CANCEL}"),
        ]
    );
}

#[test]
fn none_never_reaches_the_key_name_fallback() {
    let mut host = Fake::new();
    host.install_platform();
    host.key_name_text_succeeds = false;
    let str = key_str(&mut host, OBS_KEY_NONE);
    assert_eq!(str.text(), "");
    assert_eq!(host.count_prefix("key_to_name:"), 0);
    assert_eq!(host.trace, [name_event(OBS_KEY_NONE)]);
}

#[test]
fn meta_is_pressed_when_either_windows_key_is_down() {
    let mut host = Fake::new();
    host.left_win_down = true;
    assert!(wh::platform_is_pressed(&mut host, OBS_KEY_META));
    assert_eq!(
        host.trace,
        [
            format!("either_win:{OBS_KEY_META}:1"),
            format!("get_async_key_state:{VK_LWIN}"),
        ]
    );

    // The left key down short-circuits: the right one is never asked.
    let mut host = Fake::new();
    host.left_win_down = true;
    host.right_win_down = true;
    assert!(wh::platform_is_pressed(&mut host, OBS_KEY_META));
    assert_eq!(host.trace.len(), 2);

    let mut host = Fake::new();
    host.right_win_down = true;
    assert!(wh::platform_is_pressed(&mut host, OBS_KEY_META));
    assert_eq!(
        host.trace,
        [
            format!("either_win:{OBS_KEY_META}:1"),
            format!("get_async_key_state:{VK_LWIN}"),
            format!("get_async_key_state:{}", wk::VK_RWIN),
        ]
    );

    let mut host = Fake::new();
    assert!(!wh::platform_is_pressed(&mut host, OBS_KEY_META));
    assert_eq!(
        host.trace,
        [
            format!("either_win:{OBS_KEY_META}:1"),
            format!("get_async_key_state:{VK_LWIN}"),
            format!("get_async_key_state:{}", wk::VK_RWIN),
        ]
    );
    // Meta never asks for the vk_codes table.
    assert_eq!(host.vk_codes_calls, 0);
}

#[test]
fn a_normal_key_is_pressed_on_bit_15_only() {
    let mut host = Fake::new();
    host.install_platform();
    host.normal_key_state = i16::MIN;
    let vk = wk::virtual_key(OBS_KEY_A);
    assert!(wh::platform_is_pressed(&mut host, OBS_KEY_A));
    assert_eq!(
        host.trace,
        [
            format!("either_win:{OBS_KEY_A}:0"),
            format!("to_virtual_key:{OBS_KEY_A}:{vk}"),
            format!("get_async_key_state:{vk}"),
        ]
    );
    assert_eq!(host.vk_codes_calls, 1);

    // The low bit (pressed since the last call) is not "down".
    let mut host = Fake::new();
    host.install_platform();
    host.normal_key_state = 1;
    assert!(!wh::platform_is_pressed(&mut host, OBS_KEY_A));

    // Neither is bit 14.
    let mut host = Fake::new();
    host.install_platform();
    host.normal_key_state = 0x4000;
    assert!(!wh::platform_is_pressed(&mut host, OBS_KEY_A));
}

#[test]
fn init_fills_every_vk_code_and_answers_true() {
    let mut host = Fake::new();
    assert!(wh::platform_init(&mut host, 7));
    assert_eq!(host.platform_context, Some(1));
    assert!(host.allocated);
    assert_eq!(host.count_prefix("virtual_key:"), OBS_KEY_LAST_VALUE);
    let expected_alloc = format!("bzalloc:{}", OBS_KEY_LAST_VALUE * 4);
    assert_eq!(
        host.trace.first().map(String::as_str),
        Some(expected_alloc.as_str())
    );
    assert_eq!(host.platform_table.len(), OBS_KEY_LAST_VALUE);
    let last = i32::try_from(OBS_KEY_LAST_VALUE - 1).unwrap_or(OBS_KEY_NONE);
    for key in [OBS_KEY_A, OBS_KEY_META, OBS_KEY_VK_CANCEL, last] {
        assert_eq!(
            host.platform_table[usize::try_from(key).unwrap()],
            wk::virtual_key(key)
        );
    }
}

#[test]
fn free_frees_once_and_clears_the_pointer() {
    let mut host = Fake::new();
    host.install_platform();
    wh::platform_free(&mut host, 7);
    assert_eq!(host.trace, ["bfree"]);
    assert_eq!(host.platform_context, None);
    assert!(!host.allocated);

    // A free with no platform still calls bfree(NULL), as the C does.
    let mut host = Fake::new();
    wh::platform_free(&mut host, 7);
    assert_eq!(host.trace, ["bfree"]);
    assert_eq!(host.platform_context, None);
}

#[test]
fn virtual_key_conversions_use_the_platform_table() {
    let mut host = Fake::new();
    host.install_platform();
    let vk = wk::virtual_key(OBS_KEY_A);
    assert_eq!(wh::key_to_virtual_key(&mut host, OBS_KEY_META), VK_LWIN);
    assert_eq!(host.vk_codes_calls, 0);
    assert_eq!(wh::key_to_virtual_key(&mut host, OBS_KEY_A), vk);
    assert_eq!(host.vk_codes_calls, 1);
    assert_eq!(wh::key_from_virtual_key(&mut host, vk), OBS_KEY_A);
    assert_eq!(wh::key_from_virtual_key(&mut host, 0x6FF), OBS_KEY_NONE);
    assert_eq!(
        host.trace,
        [
            format!("to_virtual_key:{OBS_KEY_META}:{VK_LWIN}"),
            format!("to_virtual_key:{OBS_KEY_A}:{vk}"),
            format!("from_virtual_key:{vk}:{OBS_KEY_A}"),
            format!("from_virtual_key:1791:{OBS_KEY_NONE}"),
        ]
    );
}

#[test]
fn combination_joins_the_named_parts_and_skips_an_empty_first() {
    let mut host = Fake::new();
    host.install_platform();
    // Control's key name is empty in the fake, so it is skipped and no
    // leading " + " appears before Alt.
    host.key_name_text_succeeds = false;
    let mut str = FakeDstr::default();
    wh::key_combination_to_str(
        &mut host,
        KeyCombination {
            modifiers: INTERACT_ALT_KEY | INTERACT_CONTROL_KEY,
            key: OBS_KEY_A,
        },
        &mut str,
    );
    assert_eq!(
        str.text(),
        format!("key-name-{OBS_KEY_ALT} + key-name-{OBS_KEY_A}")
    );
    assert_eq!(host.count_prefix("combination:"), 1);
    assert_eq!(
        host.count_prefix(&format!(
            "combination:{}",
            INTERACT_ALT_KEY | INTERACT_CONTROL_KEY
        )),
        1
    );
}

#[test]
fn combination_needs_no_join_for_the_first_named_part() {
    let mut host = Fake::new();
    host.install_platform();
    host.key_name_text_succeeds = false;
    let mut str = FakeDstr::default();
    wh::key_combination_to_str(
        &mut host,
        KeyCombination {
            modifiers: INTERACT_CONTROL_KEY,
            key: OBS_KEY_SHIFT,
        },
        &mut str,
    );
    assert_eq!(str.text(), format!("key-name-{OBS_KEY_SHIFT}"));
    assert_eq!(host.count_prefix("dstr_cat:"), 0);
}

#[test]
fn combination_appends_to_a_prefilled_text_with_a_join() {
    let mut host = Fake::new();
    host.install_platform();
    host.key_name_text_succeeds = false;
    let mut str = FakeDstr(b"Prefix".to_vec());
    wh::key_combination_to_str(
        &mut host,
        KeyCombination {
            modifiers: 0,
            key: OBS_KEY_A,
        },
        &mut str,
    );
    assert_eq!(str.text(), format!("Prefix + key-name-{OBS_KEY_A}"));
    assert_eq!(host.count_prefix("dstr_cat: + "), 1);
}

#[test]
fn empty_combination_names_nothing() {
    let mut host = Fake::new();
    host.install_platform();
    let mut str = FakeDstr::default();
    wh::key_combination_to_str(
        &mut host,
        KeyCombination {
            modifiers: 0,
            key: OBS_KEY_NONE,
        },
        &mut str,
    );
    assert_eq!(str.text(), "");
    assert_eq!(host.trace, [format!("combination:0:{OBS_KEY_NONE}:0")]);
}
