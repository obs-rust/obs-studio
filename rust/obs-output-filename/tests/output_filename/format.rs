//! Tier 1 for `output-filename-format.c` (#6114), 1:1 with
//! `test/cmocka/test_output_filename_format.c`.

use obs_output_filename::format_filename;

fn expect(format: Option<&str>, prefix: Option<&str>, suffix: Option<&str>, expected: &str) {
    let got = format_filename(
        format.unwrap_or_default().as_bytes(),
        prefix.unwrap_or_default().as_bytes(),
        suffix.unwrap_or_default().as_bytes(),
    );
    assert_eq!(
        String::from_utf8_lossy(&got),
        expected,
        "output_filename_format({format:?}, {prefix:?}, {suffix:?})"
    );
}

/// Upstream obsproject/obs-studio#13786: with the format
/// "%CCYY-%MM-%DD %hh:%mm:%ss", Advanced mode recordings kept the ':' in
/// their names while saved replay buffers had it replaced.
const ISSUE_FORMAT: &str = "%CCYY-%MM-%DD %hh:%mm:%ss";
const ISSUE_EXPECTED: &str = "%CCYY-%MM-%DD %hh_%mm_%ss";

/// The recording path passes no prefix or suffix.
#[test]
fn recording_format_replaces_colons() {
    expect(Some(ISSUE_FORMAT), None, None, ISSUE_EXPECTED);
    expect(Some(ISSUE_FORMAT), Some(""), Some(""), ISSUE_EXPECTED);
}

/// The replay buffer path adds its prefix and suffix to the same format.
#[test]
fn replay_buffer_format_replaces_colons() {
    expect(
        Some(ISSUE_FORMAT),
        Some("Replay"),
        None,
        "Replay %CCYY-%MM-%DD %hh_%mm_%ss",
    );
    expect(
        Some(ISSUE_FORMAT),
        Some("Replay "),
        Some(" clip"),
        "Replay %CCYY-%MM-%DD %hh_%mm_%ss clip",
    );
    expect(
        Some(ISSUE_FORMAT),
        None,
        Some("clip"),
        "%CCYY-%MM-%DD %hh_%mm_%ss clip",
    );
}

/// Recording and replay buffer agree on everything except the prefix.
#[test]
fn recording_matches_replay_buffer() {
    let rec = format_filename(ISSUE_FORMAT.as_bytes(), b"", b"");
    let rb = format_filename(ISSUE_FORMAT.as_bytes(), b"Replay", b"");
    assert!(
        rb.starts_with(b"Replay ") && rec == rb[7..],
        "recording {:?} and replay buffer {:?} differ beyond the prefix",
        String::from_utf8_lossy(&rec),
        String::from_utf8_lossy(&rb)
    );
}

#[test]
fn every_reserved_character_is_replaced() {
    expect(Some(r#"a*b?c"d|e:f>g<h"#), None, None, "a_b_c_d_e_f_g_h");
}

/// Separators in the format are subdirectories; they are kept and '\' is
/// normalised to '/'. The prefix goes on the last component.
#[test]
fn subdirectories_in_format_are_kept() {
    expect(Some("clips/%hh:%mm"), None, None, "clips/%hh_%mm");
    expect(Some("clips\\%hh:%mm"), None, None, "clips/%hh_%mm");
    expect(
        Some("clips/%hh:%mm"),
        Some("Replay"),
        None,
        "clips/Replay %hh_%mm",
    );
    expect(Some("a\\b/%hh"), Some("Replay"), None, "a/b/Replay %hh");
}

#[test]
fn plain_formats_are_unchanged() {
    expect(
        Some("%CCYY-%MM-%DD %hh-%mm-%ss"),
        None,
        None,
        "%CCYY-%MM-%DD %hh-%mm-%ss",
    );
    expect(Some("café %FPS"), None, None, "café %FPS");
    expect(Some(""), None, None, "");
    expect(None, None, None, "");
}
