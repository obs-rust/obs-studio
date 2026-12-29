//! Tier 1: the inject helper's command line, on every host. The same
//! cases as the unchanged C test of `inject-process-cmdline.h`
//! (`test/cmocka/test_win_capture_ipc_null_guards.c`), plus its bound.

use obs_ipc_util::inject::{COMMAND_LINE_MAX, StartResult, command_line};

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn line(text: &str) -> Vec<u16> {
    let mut line = wide(text);
    line.push(0);
    line
}

const INJECT: &str = r"C:\obs\inject-helper64.exe";
const HOOK: &str = r"C:\obs\graphics-hook64.dll";

#[test]
fn a_direct_hook_passes_0_and_the_process_id() {
    assert_eq!(
        command_line(&wide(INJECT), &wide(HOOK), false, 12345),
        Some(line(
            r#""C:\obs\inject-helper64.exe" "C:\obs\graphics-hook64.dll" 0 12345"#
        ))
    );
}

#[test]
fn an_anti_cheat_hook_passes_1_and_the_thread_id() {
    assert_eq!(
        command_line(&wide(INJECT), &wide(HOOK), true, 67890),
        Some(line(
            r#""C:\obs\inject-helper64.exe" "C:\obs\graphics-hook64.dll" 1 67890"#
        ))
    );
}

#[test]
fn the_largest_id_is_written_in_full() {
    assert_eq!(
        command_line(&wide("a"), &wide("b"), false, u32::MAX),
        Some(line(r#""a" "b" 0 4294967295"#))
    );
}

#[test]
fn an_empty_path_builds_no_command_line() {
    assert_eq!(command_line(&[], &wide(HOOK), false, 42), None);
    assert_eq!(command_line(&wide(INJECT), &[], false, 42), None);
    assert_eq!(command_line(&[], &[], true, 42), None);
}

#[test]
fn wide_characters_outside_ascii_are_copied_unchanged() {
    // An unpaired surrogate included: Windows paths are not always UTF-16.
    let inject: Vec<u16> = wide(r"C:\Spiel Ü 夏\i.exe")
        .into_iter()
        .chain([0xD800])
        .collect();
    let built = command_line(&inject, &wide("h"), false, 7).unwrap();
    let mut expected = vec![u16::from(b'"')];
    expected.extend(&inject);
    expected.extend(wide(r#"" "h" 0 7"#));
    expected.push(0);
    assert_eq!(built, expected);
}

#[test]
fn the_line_and_its_nul_fit_the_c_buffer_and_no_more() {
    // `"a" "<hook>" 0 1`: 10 characters besides the hook path.
    let fits = "h".repeat(COMMAND_LINE_MAX - 1 - 10);
    let built = command_line(&wide("a"), &wide(&fits), false, 1).unwrap();
    assert_eq!(built.len(), COMMAND_LINE_MAX);
    assert_eq!(built.last(), Some(&0));

    let too_long = "h".repeat(COMMAND_LINE_MAX - 10);
    assert_eq!(command_line(&wide("a"), &wide(&too_long), false, 1), None);
}

#[test]
fn the_results_have_the_c_values() {
    for (raw, result) in [
        (0, StartResult::Started),
        (1, StartResult::PathsNotConverted),
        (2, StartResult::NoCommandLine),
        (3, StartResult::CreateFailed),
    ] {
        assert_eq!(result as i32, raw);
        assert_eq!(StartResult::from_raw(raw), Some(result));
    }
    assert_eq!(StartResult::from_raw(4), None);
}
