//! Tier 3: the Rust get_source_info2 and obs_enable_source_type against the
//! original C of libobs/obs-source-info-versioned.c.h, over the production
//! registry adapter on a per-thread stand-in core: the same entry (by
//! address) or none with the registry left unchanged, and the same registry,
//! byte for byte, after a switch.
//!
//! Intentional differences, excluded from the comparison and checked on the
//! Rust side alone:
//! - a NULL asked ID or name finds nothing and changes nothing; the C passes
//!   it to strcmp, which crashes once any type is registered (with none
//!   registered both find nothing, and that case is compared);
//! - a registered NULL unversioned ID matches nothing; the C would pass it
//!   to strcmp.
use core::ffi::c_char;
use obs_source::ffi::source_info_versioned::{get_source_info2, obs_enable_source_type};
use proptest::prelude::*;
use std::ffi::{CString, c_void};

type Lookup = unsafe extern "C" fn(*const c_char, u32) -> *mut c_void;
type Enable = unsafe extern "C" fn(*const c_char, bool);

unsafe extern "C" {
    fn oracle_source_info_versioned_check(
        ids: *const *const c_char,
        versions: *const u32,
        num: usize,
        id: *const c_char,
        version: u32,
        lookup: Lookup,
        rust_index: *mut isize,
        c_index: *mut isize,
    ) -> bool;
    fn oracle_source_info_versioned_unread_id(lookup: Lookup) -> bool;
    fn oracle_source_info_versioned_null_ids(lookup: Lookup) -> bool;
    fn oracle_source_info_enable_check(
        ids: *const *const c_char,
        flags: *const u32,
        num: usize,
        name: *const c_char,
        enable: bool,
        enable_fn: Enable,
        after: *mut u32,
    ) -> bool;
    fn oracle_source_info_enable_null_name(enable_fn: Enable) -> bool;
}

const CAP_DISABLED: u32 = 1 << 10;

fn c_strings(ids: &[&[u8]]) -> (Vec<CString>, Vec<*const c_char>) {
    let owned: Vec<CString> = ids.iter().map(|id| CString::new(*id).unwrap()).collect();
    let pointers = owned.iter().map(|id| id.as_ptr()).collect();
    (owned, pointers)
}

/// Registers `entries` (unversioned ID, version) on this thread and looks
/// (`id`, `version`) up on both sides; returns the index found (both sides
/// agree, or the test fails).
fn compare(entries: &[(&[u8], u32)], id: &[u8], version: u32) -> Option<usize> {
    let ids: Vec<&[u8]> = entries.iter().map(|(id, _)| *id).collect();
    let versions: Vec<u32> = entries.iter().map(|(_, version)| *version).collect();
    let (_owned, pointers) = c_strings(&ids);
    let id = CString::new(id).unwrap();
    let (mut rust, mut c) = (-2, -2);
    // SAFETY: every string and array outlives the call; the oracle builds
    // the registry on its own stack and clears the thread's core before
    // returning.
    let same = unsafe {
        oracle_source_info_versioned_check(
            pointers.as_ptr(),
            versions.as_ptr(),
            pointers.len(),
            id.as_ptr(),
            version,
            get_source_info2,
            &mut rust,
            &mut c,
        )
    };
    assert!(
        same,
        "{entries:?} {id:?} v{version}: rust found {rust}, C found {c}"
    );
    assert_eq!(rust, c);
    usize::try_from(rust).ok()
}

/// Registers `entries` (full ID, flags) twice and switches `name` on each
/// side; returns every entry's flags after (both sides agree, or the test
/// fails).
fn switch(entries: &[(&[u8], u32)], name: &[u8], enable: bool) -> Vec<u32> {
    let ids: Vec<&[u8]> = entries.iter().map(|(id, _)| *id).collect();
    let flags: Vec<u32> = entries.iter().map(|(_, flags)| *flags).collect();
    let (_owned, pointers) = c_strings(&ids);
    let name = CString::new(name).unwrap();
    let mut after = vec![0; entries.len()];
    // SAFETY: as in `compare`; `after` holds one slot per entry.
    let same = unsafe {
        oracle_source_info_enable_check(
            pointers.as_ptr(),
            flags.as_ptr(),
            pointers.len(),
            name.as_ptr(),
            enable,
            obs_enable_source_type,
            after.as_mut_ptr(),
        )
    };
    assert!(
        same,
        "{entries:?} {name:?} enable={enable}: registries differ"
    );
    after
}

#[test]
fn characterized_lookups_match_c() {
    assert_eq!(compare(&[], b"info2_dup", 0), None);
    let dup: [(&[u8], u32); 2] = [(b"info2_dup", 0), (b"info2_dup_v2", 2)];
    assert_eq!(compare(&dup, b"info2_dup", 0), Some(0));
    assert_eq!(compare(&dup, b"info2_dup_v2", 2), Some(1));
    assert_eq!(compare(&dup, b"info2_dup", 2), None);
    assert_eq!(compare(&dup, b"info2_dup_v2", 0), None);
    let versions: [(&[u8], u32); 4] = [
        (b"info2_ver", 0),
        (b"info2_ver", 1),
        (b"info2_rev", 3),
        (b"info2_rev", 0),
    ];
    assert_eq!(compare(&versions, b"info2_ver", 1), Some(1));
    assert_eq!(compare(&versions, b"info2_rev", 0), Some(3));
    assert_eq!(compare(&versions, b"info2_rev", 1), None);
    let unversioned: [(&[u8], u32); 3] = [(b"info2_x", 1), (b"info2_x_v1", 1), (b"info2_x_v1", 0)];
    for miss in [&b"INFO2_X"[..], b"info2_", b"info2_xx", b"info2_x ", b""] {
        assert_eq!(compare(&unversioned, miss, 1), None);
    }
    assert_eq!(compare(&unversioned, b"info2_x", 1), Some(0));
    assert_eq!(compare(&unversioned, b"info2_x_v1", 0), Some(2));
    // First match wins; versions are compared whole.
    let repeated: [(&[u8], u32); 4] = [(b"a", 1), (b"a", 0), (b"a", 0), (b"", u32::MAX)];
    assert_eq!(compare(&repeated, b"a", 0), Some(1));
    assert_eq!(compare(&repeated, b"a", u32::MAX), None);
    assert_eq!(compare(&repeated, b"", u32::MAX), Some(3));
    assert_eq!(
        compare(&[(b"\xc3\xa9", 0), (b"\xff", 0)], b"\xff", 0),
        Some(1)
    );
    assert_eq!(compare(&[(b"\xc3\xa9", 0)], b"e\xcc\x81", 0), None);
}

#[test]
fn characterized_switches_match_c() {
    const AUDIO: u32 = 1 << 1;
    const DO_NOT_DUPLICATE: u32 = 1 << 7;
    let b = AUDIO | DO_NOT_DUPLICATE;
    let types: [(&[u8], u32); 3] = [
        (b"info2_toggle", b),
        (b"info2_toggle_v2", AUDIO),
        (b"info2_off", AUDIO | CAP_DISABLED),
    ];
    assert_eq!(
        switch(&types, b"info2_toggle", false),
        [b | CAP_DISABLED, AUDIO, AUDIO | CAP_DISABLED]
    );
    assert_eq!(
        switch(&types, b"info2_toggle", true),
        [b, AUDIO, AUDIO | CAP_DISABLED]
    );
    assert_eq!(
        switch(&types, b"info2_toggle_v2", false),
        [b, AUDIO | CAP_DISABLED, AUDIO | CAP_DISABLED]
    );
    assert_eq!(switch(&types, b"info2_off", true), [b, AUDIO, AUDIO]);
    for miss in [
        &b"info2_missing"[..],
        b"",
        b"INFO2_TOGGLE",
        b"info2_toggle_v",
    ] {
        for enable in [false, true] {
            assert_eq!(
                switch(&types, miss, enable),
                [b, AUDIO, AUDIO | CAP_DISABLED]
            );
        }
    }
    // Every other bit kept, whatever the flags hold; the first match only.
    let dup: [(&[u8], u32); 2] = [(b"d", !CAP_DISABLED), (b"d", 0)];
    assert_eq!(switch(&dup, b"d", false), [u32::MAX, 0]);
    assert_eq!(switch(&[(b"d", u32::MAX)], b"d", true), [!CAP_DISABLED]);
    assert!(switch(&[], b"d", false).is_empty());
}

/// With nothing registered, neither side reads the asked ID: both take an
/// unreadable pointer and find nothing.
#[test]
fn empty_registry_never_reads_the_id() {
    // SAFETY: neither side dereferences the pointer with no entries; the
    // oracle installs and clears this thread's registry itself.
    assert!(unsafe { oracle_source_info_versioned_unread_id(get_source_info2) });
}

/// Intentional differences: NULL asked and registered IDs and a NULL name
/// (Rust only).
#[test]
fn null_ids_find_nothing() {
    // SAFETY: the oracle builds and clears its own registry.
    assert!(unsafe { oracle_source_info_versioned_null_ids(get_source_info2) });
    // SAFETY: as above.
    assert!(unsafe { oracle_source_info_enable_null_name(obs_enable_source_type) });
}

fn id_bytes() -> impl Strategy<Value = Vec<u8>> {
    // A small alphabet so registries hold duplicates and asked IDs match;
    // bytes 1..=255 (no interior NUL), multibyte UTF-8 and invalid bytes too.
    prop::collection::vec(
        prop_oneof![Just(b'a'), Just(b'b'), Just(b'_'), 1u8..=255],
        0..4,
    )
}

fn version() -> impl Strategy<Value = u32> {
    prop_oneof![0u32..3, Just(u32::MAX), any::<u32>()]
}

fn flags() -> impl Strategy<Value = u32> {
    prop_oneof![Just(0), Just(CAP_DISABLED), Just(u32::MAX), any::<u32>()]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(512)))]
    #[test]
    fn random_lookups_match_c(
        entries in prop::collection::vec((id_bytes(), version()), 0..12),
        id in id_bytes(),
        asked in version(),
    ) {
        let entries: Vec<(&[u8], u32)> =
            entries.iter().map(|(id, version)| (id.as_slice(), *version)).collect();
        let expected = entries
            .iter()
            .position(|(entry, version)| *entry == id.as_slice() && *version == asked);
        prop_assert_eq!(compare(&entries, &id, asked), expected);
    }

    #[test]
    fn random_switches_match_c(
        entries in prop::collection::vec((id_bytes(), flags()), 0..12),
        name in id_bytes(),
        enable in any::<bool>(),
    ) {
        let entries: Vec<(&[u8], u32)> =
            entries.iter().map(|(id, flags)| (id.as_slice(), *flags)).collect();
        let mut expected: Vec<u32> = entries.iter().map(|(_, flags)| *flags).collect();
        if let Some(found) = entries.iter().position(|(id, _)| *id == name.as_slice()) {
            expected[found] = if enable {
                expected[found] & !CAP_DISABLED
            } else {
                expected[found] | CAP_DISABLED
            };
        }
        prop_assert_eq!(switch(&entries, &name, enable), expected);
    }
}
