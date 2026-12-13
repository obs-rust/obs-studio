//! Tier 3: the Rust find_encoder and find_output against the original C of
//! libobs/obs-encoder-info-lookup.c.h and libobs/obs-output-info-lookup.c.h,
//! over the production registry adapter on per-thread stand-in cores: the
//! same entry (by address) or none, and the registry and core left
//! unchanged.
//!
//! Intentional differences, excluded from the comparison and checked on the
//! Rust side alone:
//! - a NULL asked encoder ID finds nothing; the original find_encoder()
//!   passes it to strcmp, which crashes once any type is registered (with
//!   none registered both find nothing, and that case is compared; a NULL
//!   asked output ID is compared over every registry, find_output() returns
//!   NULL for it too);
//! - a registered NULL ID matches nothing; both originals would pass it to
//!   strcmp.
use core::ffi::{c_char, c_void};
use obs_output::ffi::info_lookup::{find_encoder, find_output};
use proptest::prelude::*;
use std::ffi::CString;

type EncoderLookup = unsafe extern "C" fn(*const c_char) -> *mut c_void;
type OutputLookup = unsafe extern "C" fn(*const c_char) -> *const c_void;

unsafe extern "C" {
    fn oracle_encoder_info_lookup_check(
        ids: *const *const c_char,
        num: usize,
        id: *const c_char,
        lookup: EncoderLookup,
        rust_index: *mut isize,
        c_index: *mut isize,
    ) -> bool;
    fn oracle_output_info_lookup_check(
        ids: *const *const c_char,
        num: usize,
        id: *const c_char,
        lookup: OutputLookup,
        rust_index: *mut isize,
        c_index: *mut isize,
    ) -> bool;
    fn oracle_info_lookup_unread_id(encoder: EncoderLookup, output: OutputLookup) -> bool;
    fn oracle_info_lookup_null_ids(encoder: EncoderLookup, output: OutputLookup) -> bool;
}

#[derive(Clone, Copy, Debug)]
enum Kind {
    Encoder,
    Output,
}

/// Registers `ids` on this thread as `kind` types and looks `id` up on both
/// sides; returns the index found (both sides agree, or the test fails).
fn compare(kind: Kind, ids: &[&[u8]], id: Option<&[u8]>) -> Option<usize> {
    let owned: Vec<CString> = ids.iter().map(|id| CString::new(*id).unwrap()).collect();
    let pointers: Vec<*const c_char> = owned.iter().map(|id| id.as_ptr()).collect();
    let id = id.map(|id| CString::new(id).unwrap());
    let id = id.as_ref().map_or(core::ptr::null(), |id| id.as_ptr());
    let (mut rust, mut c) = (-2, -2);
    // SAFETY: every string outlives the call; the oracle builds the registry
    // on its own stack and restores the thread's core before returning.
    let same = unsafe {
        match kind {
            Kind::Encoder => oracle_encoder_info_lookup_check(
                pointers.as_ptr(),
                pointers.len(),
                id,
                find_encoder,
                &mut rust,
                &mut c,
            ),
            Kind::Output => oracle_output_info_lookup_check(
                pointers.as_ptr(),
                pointers.len(),
                id,
                find_output,
                &mut rust,
                &mut c,
            ),
        }
    };
    assert!(same, "{kind:?} ids {ids:?}: rust found {rust}, C found {c}");
    assert_eq!(rust, c);
    usize::try_from(rust).ok()
}

const KINDS: [Kind; 2] = [Kind::Encoder, Kind::Output];

#[test]
fn characterized_cases_match_c() {
    for kind in KINDS {
        assert_eq!(compare(kind, &[], Some(b"lookup_first")), None);
        assert_eq!(compare(kind, &[], Some(b"")), None);
        let ids: [&[u8]; 2] = [b"lookup_first", b"lookup_second"];
        assert_eq!(compare(kind, &ids, Some(b"lookup_first")), Some(0));
        assert_eq!(compare(kind, &ids, Some(b"lookup_second")), Some(1));
        for miss in [
            &b""[..],
            b"lookup",
            b"lookup_firs",
            b"lookup_first ",
            b"lookup_firstx",
            b"LOOKUP_FIRST",
            b"Lookup_first",
            b"lookup_third",
        ] {
            assert_eq!(compare(kind, &ids, Some(miss)), None);
        }
        let case: [&[u8]; 2] = [b"lookup_case", b"LOOKUP_CASE"];
        assert_eq!(compare(kind, &case, Some(b"LOOKUP_CASE")), Some(1));
        assert_eq!(compare(kind, &case, Some(b"Lookup_Case")), None);
        let dup: [&[u8]; 3] = [b"a", b"lookup_dup", b"lookup_dup"];
        assert_eq!(compare(kind, &dup, Some(b"lookup_dup")), Some(1));
        assert_eq!(compare(kind, &[b"", b"a"], Some(b"")), Some(0));
        assert_eq!(
            compare(kind, &[b"\xc3\xa9", b"\xff"], Some(b"\xff")),
            Some(1)
        );
        assert_eq!(compare(kind, &[b"\xc3\xa9"], Some(b"e\xcc\x81")), None);
        let twelve: Vec<Vec<u8>> = (0..12)
            .map(|i| format!("lookup_{i}").into_bytes())
            .collect();
        let twelve: Vec<&[u8]> = twelve.iter().map(Vec::as_slice).collect();
        for (index, id) in twelve.iter().enumerate() {
            assert_eq!(compare(kind, &twelve, Some(id)), Some(index));
        }
        assert_eq!(compare(kind, &twelve, Some(b"lookup_12")), None);
        // A NULL ID with nothing registered: neither C loop runs.
        assert_eq!(compare(kind, &[], None), None);
    }
    // find_output() returns NULL for a NULL ID before its loop.
    assert_eq!(compare(Kind::Output, &[b"a", b""], None), None);
}

/// With nothing registered, no side reads the asked ID: all take an
/// unreadable pointer and find nothing; find_output reads no core for NULL.
#[test]
fn empty_registry_never_reads_the_id() {
    // SAFETY: no side dereferences the pointer with no entries; the oracle
    // installs and restores this thread's cores.
    assert!(unsafe { oracle_info_lookup_unread_id(find_encoder, find_output) });
}

/// Intentional differences: NULL asked and registered IDs (Rust only).
#[test]
fn null_ids_find_nothing() {
    // SAFETY: the oracle builds its own registries and restores the cores.
    assert!(unsafe { oracle_info_lookup_null_ids(find_encoder, find_output) });
}

fn id_bytes() -> impl Strategy<Value = Vec<u8>> {
    // A small alphabet so registries hold duplicates and asked IDs match;
    // bytes 1..=255 (no interior NUL), multibyte UTF-8 and invalid bytes too.
    prop::collection::vec(
        prop_oneof![Just(b'a'), Just(b'b'), Just(b'_'), 1u8..=255],
        0..4,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(512)))]
    #[test]
    fn random_registries_match_c(
        ids in prop::collection::vec(id_bytes(), 0..=12),
        id in id_bytes(),
        output in any::<bool>(),
    ) {
        let kind = if output { Kind::Output } else { Kind::Encoder };
        let ids: Vec<&[u8]> = ids.iter().map(Vec::as_slice).collect();
        let expected = ids.iter().position(|entry| *entry == id.as_slice());
        prop_assert_eq!(compare(kind, &ids, Some(&id)), expected);
    }
}
