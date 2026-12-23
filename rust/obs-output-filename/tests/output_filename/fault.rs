//! Tier 1 fault injection for `format_filename` (#6114): deliberately break
//! the formatter with adversarial bytes the C tests never exercise — every
//! reserved character, separators in every position, spaces, and non-UTF-8 —
//! and check it never panics and matches `frontend/utility/output-filename-
//! format.c.h` byte for byte.
//!
//! The safe core works on bytes and its contract (enforced by the FFI shim,
//! which converts each argument with `CStr::from_ptr(...).to_bytes()`) is that
//! the inputs carry no interior NUL: a C string ends at its first NUL, so the
//! shim hands the core a NUL-free slice. The generator therefore produces
//! NUL-free bytes, the only inputs the core ever sees through the public ABI.
//! A panic, a divergence from the C reference, or a length past the C
//! allocation bound is the bug this catches.

use proptest::prelude::*;

use obs_output_filename::format_filename;

/// The C `replace_reserved`, byte for byte.
fn c_replace_reserved(byte: u8) -> u8 {
    match byte {
        b'\\' => b'/',
        b'*' | b'?' | b'"' | b'|' | b':' | b'>' | b'<' => b'_',
        other => other,
    }
}

/// A byte-for-byte port of `output_filename_format` over NUL-free `&[u8]`.
fn c_format(format: &[u8], prefix: &[u8], suffix: &[u8]) -> Vec<u8> {
    let format_len = format.len();
    let prefix_len = prefix.len();
    let suffix_len = suffix.len();
    let prefix_space = !prefix.is_empty() && prefix[prefix_len - 1] != b' ';
    let suffix_space = !suffix.is_empty() && suffix[0] != b' ';

    // The prefix goes in front of the last path component.
    let mut insert_pos = 0usize;
    for (i, &byte) in format.iter().enumerate().take(format_len) {
        if byte == b'/' || byte == b'\\' {
            insert_pos = i + 1;
        }
    }

    let mut out = Vec::with_capacity(
        format_len
            + prefix_len
            + usize::from(prefix_space)
            + usize::from(suffix_space)
            + suffix_len,
    );
    out.extend_from_slice(&format[..insert_pos]);
    out.extend_from_slice(prefix);
    if prefix_space {
        out.push(b' ');
    }
    out.extend_from_slice(&format[insert_pos..]);
    if suffix_space {
        out.push(b' ');
    }
    out.extend_from_slice(suffix);

    for byte in &mut out {
        *byte = c_replace_reserved(*byte);
    }
    out
}

/// NUL-free bytes that exercise the reserved set, separators, spaces and
/// non-UTF-8 — every byte the safe core can receive through the C ABI.
fn adversarial_byte() -> impl Strategy<Value = u8> {
    prop_oneof![
        Just(b'/'),
        Just(b'\\'),
        Just(b'*'),
        Just(b'?'),
        Just(b'"'),
        Just(b'|'),
        Just(b':'),
        Just(b'>'),
        Just(b'<'),
        Just(b' '),
        0x01u8..=0x7Fu8,
        0x80u8..=0xFFu8,
    ]
}

fn adversarial_bytes() -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(adversarial_byte(), 0..40)
}

proptest! {
    /// The formatter never panics and matches the C reference over arbitrary
    /// NUL-free bytes, including every reserved character and non-UTF-8.
    #[test]
    fn never_panics_and_matches_c(
        format in adversarial_bytes(),
        prefix in adversarial_bytes(),
        suffix in adversarial_bytes(),
    ) {
        let got = format_filename(&format, &prefix, &suffix);
        let want = c_format(&format, &prefix, &suffix);
        prop_assert_eq!(
            got,
            want,
            "format={:?} prefix={:?} suffix={:?}",
            format,
            prefix,
            suffix
        );
    }

    /// The output length never exceeds `format_len + prefix_len + suffix_len
    /// + 2`, the worst-case payload length with both optional spaces. The C
    /// allocation is the actual payload plus one byte for the NUL terminator
    /// (C adds only the optional spaces that apply, not always two), so this
    /// worst-case payload bound plus the terminator is the largest buffer the
    /// C would malloc and a future change must not exceed it.
    #[test]
    fn length_within_c_allocation_bound(
        format in adversarial_bytes(),
        prefix in adversarial_bytes(),
        suffix in adversarial_bytes(),
    ) {
        let got = format_filename(&format, &prefix, &suffix);
        let bound = format.len() + prefix.len() + suffix.len() + 2;
        prop_assert!(got.len() <= bound, "len {} > bound {}", got.len(), bound);
    }

    /// A separator anywhere in the format puts the prefix after the last one,
    /// matching the C loop that scans the whole format for the last slash.
    #[test]
    fn prefix_follows_last_separator(
        head in prop::collection::vec(adversarial_byte(), 0..20),
        sep in prop::sample::select(vec![b'/', b'\\']),
        tail in prop::collection::vec(adversarial_byte(), 0..20),
        prefix in adversarial_bytes(),
        suffix in adversarial_bytes(),
    ) {
        let mut format = head.clone();
        format.push(sep);
        format.extend_from_slice(&tail);
        let got = format_filename(&format, &prefix, &suffix);
        let want = c_format(&format, &prefix, &suffix);
        prop_assert_eq!(got, want);
    }
}

/// Hand-written edge cases the generator may miss: empty format with a prefix,
/// a format that is only separators, and a prefix/suffix that is only spaces.
#[test]
fn edge_cases_do_not_panic() {
    // Empty format, non-empty prefix: insert_pos is 0, prefix goes in front.
    let got = format_filename(b"", b"Replay", b"");
    assert_eq!(got, b"Replay ");

    // Format that is only separators: the prefix goes after the last slash.
    let got = format_filename(b"///", b"Replay", b"");
    assert_eq!(got, b"///Replay ");

    // Prefix that is only a space: it goes in front (insert_pos 0), and no
    // extra space is added because the prefix already ends with a space.
    let got = format_filename(b"%hh", b" ", b"");
    assert_eq!(got, b" %hh");

    // Suffix that is only a space: it goes after, and no extra space is added
    // because the suffix already starts with a space.
    let got = format_filename(b"%hh", b"", b" ");
    assert_eq!(got, b"%hh ");

    // Every reserved character in one string: \ * ? " | : > < (8 chars).
    let got = format_filename(b"\\*?\"|:<>", b"", b"");
    assert_eq!(got, b"/_______");

    // Invalid UTF-8 bytes pass through unchanged (the core is byte-based).
    let got = format_filename(&[0xFF], b"", b"");
    assert_eq!(got, [0xFF]);
}
