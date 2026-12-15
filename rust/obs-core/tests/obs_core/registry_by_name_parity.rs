//! Tier 3: the original extracted `obs_get_output_by_name()`,
//! `obs_get_encoder_by_name()` and `obs_get_service_by_name()` (with verbatim
//! `libobs/obs-context-name-lookup.h`) versus the Rust shims on one recording
//! real-header `obs_core` fixture (`oracle/registry_by_name.c`), through the
//! real-named private adapters of `libobs/obs-registry-by-name-fields.c.h`.
//!
//! Compared: lock/unlock and `obs_*_get_ref` trace with kind/index/live-or-dying
//! markers and unlocked-access checks, returned pointer identity (tag), final
//! pool bytes and refcounts, unchanged list heads, and every mutex released.
//! Cases: empty lists, single/multiple entries, duplicates (newest wins),
//! private entries skipped, case sensitivity, prefix/empty misses, dying
//! entries (`refs == 0`), uthash (`hh.tbl != NULL`) lists, and 256 proptest
//! cases. Seven shim mutants prove the probe catches every broken step.
//!
//! Excluded: uninitialized core, NULL query on non-empty public/hashed lists
//! (original C `strcmp`/`HASH_FIND_STR` UB), dead listed contexts and
//! concurrent mutations. No intentional differences.
use core::ffi::{CStr, c_char, c_void};
use core::ptr;
use std::ffi::CString;

use obs_core::ffi::registry_by_name::{
    obs_get_encoder_by_name, obs_get_output_by_name, obs_get_service_by_name,
};
use proptest::prelude::*;

const LIST: usize = 8;

type LookupFn = unsafe extern "C" fn(*const c_char) -> *mut c_void;

const SHIMS: [LookupFn; 3] = [
    obs_get_output_by_name,
    obs_get_encoder_by_name,
    obs_get_service_by_name,
];

#[repr(C)]
struct Case {
    names: *const *const c_char,
    privates: *const u8,
    refs: *const u8,
    count: usize,
    kind: u8,
    use_hash: u8,
    query_name: *const c_char,
}

unsafe extern "C" {
    fn oracle_registry_by_name_probe(candidates: *const LookupFn, case: *const Case) -> u32;
    fn oracle_registry_by_name_original(case: *const Case, trace: *mut c_char, size: usize) -> u32;
    fn oracle_registry_by_name_adapters() -> bool;
}

fn probe_with(
    candidates: &[LookupFn; 3],
    names: &[&str],
    privates: &[u8],
    refs: &[u8],
    kind: u8,
    use_hash: bool,
    query: Option<&str>,
) -> u32 {
    assert_eq!(names.len(), privates.len());
    assert_eq!(names.len(), refs.len());
    let c_names: Vec<CString> = names.iter().map(|s| CString::new(*s).unwrap()).collect();
    let ptrs: Vec<*const c_char> = c_names.iter().map(|s| s.as_ptr()).collect();
    let c_query = query.map(|s| CString::new(s).unwrap());
    let case = Case {
        names: ptrs.as_ptr(),
        privates: privates.as_ptr(),
        refs: refs.as_ptr(),
        count: names.len(),
        kind,
        use_hash: u8::from(use_hash),
        query_name: c_query.as_ref().map_or(ptr::null(), |s| s.as_ptr()),
    };
    // SAFETY: pointers stay valid for the duration of the oracle probe.
    unsafe { oracle_registry_by_name_probe(candidates.as_ptr(), &case) }
}

fn probe(
    names: &[&str],
    privates: &[u8],
    refs: &[u8],
    kind: u8,
    use_hash: bool,
    query: Option<&str>,
) -> u32 {
    probe_with(&SHIMS, names, privates, refs, kind, use_hash, query)
}

fn original(
    names: &[&str],
    privates: &[u8],
    refs: &[u8],
    kind: u8,
    use_hash: bool,
    query: Option<&str>,
) -> (u32, String) {
    let c_names: Vec<CString> = names.iter().map(|s| CString::new(*s).unwrap()).collect();
    let ptrs: Vec<*const c_char> = c_names.iter().map(|s| s.as_ptr()).collect();
    let c_query = query.map(|s| CString::new(s).unwrap());
    let case = Case {
        names: ptrs.as_ptr(),
        privates: privates.as_ptr(),
        refs: refs.as_ptr(),
        count: names.len(),
        kind,
        use_hash: u8::from(use_hash),
        query_name: c_query.as_ref().map_or(ptr::null(), |s| s.as_ptr()),
    };
    let mut trace = [0 as c_char; 256];
    // SAFETY: buffer is writable for its length; oracle NUL-terminates it.
    let tag = unsafe { oracle_registry_by_name_original(&case, trace.as_mut_ptr(), trace.len()) };
    // SAFETY: NUL-terminated by oracle.
    let text = unsafe { CStr::from_ptr(trace.as_ptr()) }
        .to_str()
        .unwrap()
        .to_owned();
    (tag, text)
}

#[test]
fn real_adapters_read_the_real_fields() {
    // SAFETY: oracle owns and disarms its own fixture.
    assert!(unsafe { oracle_registry_by_name_adapters() });
}

#[test]
fn original_c_is_the_characterized_lookup() {
    // Empty list: lock, unlock, NULL (even with NULL query name).
    assert_eq!(
        original(&[], &[], &[], 0, false, Some("x")),
        (0, "L0U0".into())
    );
    assert_eq!(original(&[], &[], &[], 1, false, None), (0, "L1U1".into()));

    // Private head skipped, newest public duplicate matched and addref'd.
    let (tag, trace) = original(
        &["svc", "svc", "svc"],
        &[1, 0, 0],
        &[1, 1, 1],
        2,
        false,
        Some("svc"),
    );
    assert_eq!(tag, 1 + 2 * LIST as u32 + 1);
    assert_eq!(trace, "L2g2b+U2");

    // Dying entry (refs == 0): addref returns NULL ('-'), and so does the
    // lookup (#6486): the entry is not handed out without a reference.
    let (tag, trace) = original(&["dying"], &[0], &[0], 0, false, Some("dying"));
    assert_eq!(tag, 0);
    assert_eq!(trace, "L0g0a-U0");

    // Hash-table lookup matches by name.
    let (tag, trace) = original(&["alpha", "beta"], &[0, 0], &[1, 2], 1, true, Some("beta"));
    assert_eq!(tag, 1 + LIST as u32 + 1);
    assert_eq!(trace, "L1g1b+U1");
}

#[test]
fn characterized_edges_match_original_c() {
    let queries: &[Option<&str>] = &[
        Some("registry name"),
        Some("Registry name"),
        Some("registry"),
        Some(""),
        Some("other"),
        Some("shared"),
    ];
    for kind in 0..3_u8 {
        // Empty list, including NULL query name.
        assert_eq!(probe(&[], &[], &[], kind, false, None), 0);
        for &q in queries {
            assert_eq!(probe(&[], &[], &[], kind, false, q), 0);
        }
        // All-private list, including NULL query name.
        assert_eq!(probe(&["registry name"], &[1], &[1], kind, false, None), 0);

        // Linear lists: duplicates, private entries, dying entries, misses.
        let linear_cases: &[(&[&str], &[u8], &[u8])] = &[
            (&["registry name"], &[0], &[1]),
            (&["registry name"], &[0], &[0]),
            (&["registry name"], &[1], &[1]),
            (&["registry name", "registry name"], &[0, 0], &[1, 1]),
            (
                &["registry name", "registry name", "registry name"],
                &[1, 0, 0],
                &[1, 1, 2],
            ),
            (
                &["other", "registry name", "shared"],
                &[0, 0, 0],
                &[1, 0, 1],
            ),
            (&["", "registry", "Registry name"], &[0, 0, 0], &[1, 1, 1]),
        ];
        for &(names, privs, refs) in linear_cases {
            for &q in queries {
                assert_eq!(
                    probe(names, privs, refs, kind, false, q),
                    0,
                    "linear kind={kind} names={names:?} privs={privs:?} refs={refs:?} q={q:?}"
                );
            }
        }

        // Hash-table lists.
        let hash_cases: &[(&[&str], &[u8], &[u8])] = &[
            (&["registry name"], &[0], &[1]),
            (&["registry name"], &[0], &[0]),
            (
                &["other", "registry name", "shared"],
                &[0, 0, 0],
                &[1, 2, 0],
            ),
            (&["", "registry", "Registry name"], &[0, 0, 0], &[1, 1, 1]),
        ];
        for &(names, privs, refs) in hash_cases {
            for &q in queries {
                assert_eq!(
                    probe(names, privs, refs, kind, true, q),
                    0,
                    "hash kind={kind} names={names:?} refs={refs:?} q={q:?}"
                );
            }
        }
    }
}

// Mutants: verify the parity probe catches every broken behavior.

fn with_mutant(kind: usize, mutant: LookupFn) -> [LookupFn; 3] {
    let mut shims = SHIMS;
    shims[kind] = mutant;
    shims
}

unsafe extern "C" fn mutant_wrong_kind(name: *const c_char) -> *mut c_void {
    // SAFETY: calls outputs lookup for another kind.
    unsafe { obs_get_output_by_name(name) }
}

unsafe extern "C" fn mutant_skip_addref(name: *const c_char) -> *mut c_void {
    unsafe extern "C" {
        fn obs_registry_by_name_lock(kind: u32);
        fn obs_registry_by_name_unlock(kind: u32);
        fn obs_registry_by_name_first(kind: u32) -> *mut c_void;
        fn obs_registry_by_name_is_private(context: *const c_void) -> bool;
        fn obs_registry_by_name_name(context: *const c_void) -> *const c_char;
        fn obs_registry_by_name_next(context: *const c_void) -> *mut c_void;
    }
    // SAFETY: test-only mutant exercising the recording adapters.
    unsafe {
        obs_registry_by_name_lock(0);
        let mut cur = obs_registry_by_name_first(0);
        let target = CStr::from_ptr(name);
        while !cur.is_null() {
            if !obs_registry_by_name_is_private(cur)
                && CStr::from_ptr(obs_registry_by_name_name(cur)) == target
            {
                break;
            }
            cur = obs_registry_by_name_next(cur);
        }
        obs_registry_by_name_unlock(0);
        cur
    }
}

unsafe extern "C" fn mutant_no_lock(name: *const c_char) -> *mut c_void {
    unsafe extern "C" {
        fn obs_registry_by_name_first(kind: u32) -> *mut c_void;
        fn obs_registry_by_name_addref_safe(kind: u32, context: *mut c_void) -> *mut c_void;
    }
    let _ = name;
    // SAFETY: test-only mutant intentionally omitting lock/unlock.
    unsafe {
        let head = obs_registry_by_name_first(0);
        if head.is_null() {
            return head;
        }
        obs_registry_by_name_addref_safe(0, head)
    }
}

unsafe extern "C" fn mutant_include_private(name: *const c_char) -> *mut c_void {
    unsafe extern "C" {
        fn obs_registry_by_name_lock(kind: u32);
        fn obs_registry_by_name_unlock(kind: u32);
        fn obs_registry_by_name_first(kind: u32) -> *mut c_void;
        fn obs_registry_by_name_name(context: *const c_void) -> *const c_char;
        fn obs_registry_by_name_next(context: *const c_void) -> *mut c_void;
        fn obs_registry_by_name_addref_safe(kind: u32, context: *mut c_void) -> *mut c_void;
    }
    // SAFETY: test-only mutant ignoring the private flag.
    unsafe {
        obs_registry_by_name_lock(2);
        let mut cur = obs_registry_by_name_first(2);
        let target = CStr::from_ptr(name);
        while !cur.is_null() {
            if CStr::from_ptr(obs_registry_by_name_name(cur)) == target {
                cur = obs_registry_by_name_addref_safe(2, cur);
                break;
            }
            cur = obs_registry_by_name_next(cur);
        }
        obs_registry_by_name_unlock(2);
        cur
    }
}

unsafe extern "C" fn mutant_case_insensitive(name: *const c_char) -> *mut c_void {
    unsafe extern "C" {
        fn obs_registry_by_name_lock(kind: u32);
        fn obs_registry_by_name_unlock(kind: u32);
        fn obs_registry_by_name_first(kind: u32) -> *mut c_void;
        fn obs_registry_by_name_is_private(context: *const c_void) -> bool;
        fn obs_registry_by_name_name(context: *const c_void) -> *const c_char;
        fn obs_registry_by_name_next(context: *const c_void) -> *mut c_void;
        fn obs_registry_by_name_addref_safe(kind: u32, context: *mut c_void) -> *mut c_void;
    }
    // SAFETY: test-only mutant matching ASCII case-insensitively.
    unsafe {
        obs_registry_by_name_lock(0);
        let mut cur = obs_registry_by_name_first(0);
        let target = CStr::from_ptr(name).to_bytes();
        while !cur.is_null() {
            if !obs_registry_by_name_is_private(cur)
                && CStr::from_ptr(obs_registry_by_name_name(cur))
                    .to_bytes()
                    .eq_ignore_ascii_case(target)
            {
                cur = obs_registry_by_name_addref_safe(0, cur);
                break;
            }
            cur = obs_registry_by_name_next(cur);
        }
        obs_registry_by_name_unlock(0);
        cur
    }
}

unsafe extern "C" fn mutant_pick_oldest(name: *const c_char) -> *mut c_void {
    unsafe extern "C" {
        fn obs_registry_by_name_lock(kind: u32);
        fn obs_registry_by_name_unlock(kind: u32);
        fn obs_registry_by_name_first(kind: u32) -> *mut c_void;
        fn obs_registry_by_name_is_private(context: *const c_void) -> bool;
        fn obs_registry_by_name_name(context: *const c_void) -> *const c_char;
        fn obs_registry_by_name_next(context: *const c_void) -> *mut c_void;
        fn obs_registry_by_name_addref_safe(kind: u32, context: *mut c_void) -> *mut c_void;
    }
    // SAFETY: test-only mutant returning the last matching entry instead of first.
    unsafe {
        obs_registry_by_name_lock(0);
        let mut cur = obs_registry_by_name_first(0);
        let mut found = ptr::null_mut();
        let target = CStr::from_ptr(name);
        while !cur.is_null() {
            if !obs_registry_by_name_is_private(cur)
                && CStr::from_ptr(obs_registry_by_name_name(cur)) == target
            {
                found = cur;
            }
            cur = obs_registry_by_name_next(cur);
        }
        if !found.is_null() {
            found = obs_registry_by_name_addref_safe(0, found);
        }
        obs_registry_by_name_unlock(0);
        found
    }
}

unsafe extern "C" fn mutant_always_null(name: *const c_char) -> *mut c_void {
    let _ = name;
    unsafe extern "C" {
        fn obs_registry_by_name_lock(kind: u32);
        fn obs_registry_by_name_unlock(kind: u32);
    }
    // SAFETY: test-only mutant always returning NULL.
    unsafe {
        obs_registry_by_name_lock(1);
        obs_registry_by_name_unlock(1);
    }
    ptr::null_mut()
}

#[test]
fn parity_probe_rejects_shim_mutants() {
    assert_ne!(
        probe_with(
            &with_mutant(1, mutant_wrong_kind),
            &["enc"],
            &[0],
            &[1],
            1,
            false,
            Some("enc")
        ),
        0
    );
    assert_ne!(
        probe_with(
            &with_mutant(0, mutant_skip_addref),
            &["out"],
            &[0],
            &[1],
            0,
            false,
            Some("out")
        ),
        0
    );
    assert_ne!(
        probe_with(
            &with_mutant(0, mutant_no_lock),
            &["out"],
            &[0],
            &[1],
            0,
            false,
            Some("out")
        ),
        0
    );
    assert_ne!(
        probe_with(
            &with_mutant(2, mutant_include_private),
            &["svc", "svc"],
            &[1, 0],
            &[1, 1],
            2,
            false,
            Some("svc")
        ),
        0
    );
    assert_ne!(
        probe_with(
            &with_mutant(0, mutant_case_insensitive),
            &["Out"],
            &[0],
            &[1],
            0,
            false,
            Some("out")
        ),
        0
    );
    assert_ne!(
        probe_with(
            &with_mutant(0, mutant_pick_oldest),
            &["dup", "dup"],
            &[0, 0],
            &[1, 1],
            0,
            false,
            Some("dup")
        ),
        0
    );
    assert_ne!(
        probe_with(
            &with_mutant(1, mutant_always_null),
            &["enc"],
            &[0],
            &[1],
            1,
            false,
            Some("enc")
        ),
        0
    );
}

const NAME_POOL: &[&str] = &["", "a", "A", "ab", "alpha", "Alpha", "beta", "shared"];

fn entry_strategy() -> impl Strategy<Value = (&'static str, u8, u8)> {
    (
        prop::sample::select(NAME_POOL),
        prop_oneof![3 => Just(0_u8), 1 => Just(1_u8)],
        prop_oneof![1 => Just(0_u8), 3 => 1..4_u8],
    )
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn any_registry_lookup_matches_original_c(
        entries in proptest::collection::vec(entry_strategy(), 0..=LIST),
        kind in 0..3_u8,
        use_hash in any::<bool>(),
        query in prop::sample::select(NAME_POOL),
    ) {
        let names: Vec<&str> = entries.iter().map(|e| e.0).collect();
        let privates: Vec<u8> = entries.iter().map(|e| e.1).collect();
        let refs: Vec<u8> = entries.iter().map(|e| e.2).collect();
        prop_assert_eq!(probe(&names, &privates, &refs, kind, use_hash, Some(query)), 0);
    }
}
