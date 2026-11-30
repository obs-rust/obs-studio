//! Tier 3: the Rust source type owner registry against the original C of
//! libobs/obs-source-owners.c.h (oracle/source_owners.c, its own table under
//! oracle_ names). Both start empty and run the same random sequence of
//! registrations (NULL, empty and repeated IDs, NULL owners), lookups, frees
//! and owner-name queries on real-header fixture sources (NULL source, NULL
//! type ID, with and without an owner module, a module with a NULL name);
//! every lookup and query must give the same string, or NULL on both, and a
//! module's name must be the module's own pointer on both.
use core::ffi::c_char;
use obs_source::ffi::source_owners::{
    obs_register_source_owner, obs_source_get_owner_mod_name, obs_source_get_registered_owner,
    obs_source_owners_free,
};
use proptest::prelude::*;
use std::ffi::{CStr, c_void};
use std::sync::{Mutex, PoisonError};

unsafe extern "C" {
    fn oracle_obs_register_source_owner(type_id: *const c_char, owner: *const c_char);
    fn oracle_obs_source_get_registered_owner(type_id: *const c_char) -> *const c_char;
    fn oracle_obs_source_owners_free();
    fn oracle_obs_source_get_owner_mod_name(source: *const c_void) -> *const c_char;
    fn oracle_source_owners_source_new(
        unversioned_id: *const c_char,
        has_module: bool,
        mod_name: *const c_char,
    ) -> *mut c_void;
    fn oracle_source_owners_source_free(source: *mut c_void);
}

/// Both tables are process-wide.
static TABLES: Mutex<()> = Mutex::new(());

/// The IDs and owners the sequences pick from: `None` is NULL.
const IDS: [Option<&CStr>; 6] = [
    None,
    Some(c""),
    Some(c"owner_a"),
    Some(c"owner_ab"),
    Some(c"Owner_a"),
    Some(c"\xff\x01"),
];
const OWNERS: [Option<&CStr>; 4] = [
    None,
    Some(c"script a.lua"),
    Some(c"script b.lua"),
    Some(c""),
];

#[derive(Clone, Debug)]
enum Op {
    Register(usize, usize),
    Get(usize),
    Free,
    /// The source's type ID, whether it has an owner module, and the
    /// module's name (an `OWNERS` index); `None`: a NULL source.
    ModName(Option<(usize, bool, usize)>),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => (0..IDS.len(), 0..OWNERS.len()).prop_map(|(id, owner)| Op::Register(id, owner)),
        2 => (0..IDS.len()).prop_map(Op::Get),
        1 => Just(Op::Free),
        2 => proptest::option::weighted(0.9, (0..IDS.len(), any::<bool>(), 0..OWNERS.len()))
            .prop_map(Op::ModName),
    ]
}

fn ptr(text: Option<&CStr>) -> *const c_char {
    text.map_or(core::ptr::null(), CStr::as_ptr)
}

/// # Safety
/// `text` is NULL or a readable NUL-terminated string.
unsafe fn read(text: *const c_char) -> Option<Vec<u8>> {
    // SAFETY: the caller's contract.
    (!text.is_null()).then(|| unsafe { CStr::from_ptr(text) }.to_bytes().to_vec())
}

fn run(ops: &[Op]) {
    let _tables = TABLES.lock().unwrap_or_else(PoisonError::into_inner);
    // SAFETY: frees each side's own table; nothing holds an owner across.
    unsafe {
        obs_source_owners_free();
        oracle_obs_source_owners_free();
    }
    for (step, op) in ops.iter().enumerate() {
        match *op {
            Op::Register(id, owner) => {
                // SAFETY: NULL or static NUL-terminated strings.
                unsafe {
                    obs_register_source_owner(ptr(IDS[id]), ptr(OWNERS[owner]));
                    oracle_obs_register_source_owner(ptr(IDS[id]), ptr(OWNERS[owner]));
                }
            }
            Op::Get(id) => {
                // SAFETY: as above; each result is read before the next call.
                let (rust, c) = unsafe {
                    (
                        read(obs_source_get_registered_owner(ptr(IDS[id]))),
                        read(oracle_obs_source_get_registered_owner(ptr(IDS[id]))),
                    )
                };
                assert_eq!(rust, c, "step {step}: {op:?} in {ops:?}");
            }
            Op::Free => {
                // SAFETY: as at the start.
                unsafe {
                    obs_source_owners_free();
                    oracle_obs_source_owners_free();
                }
            }
            Op::ModName(None) => {
                // SAFETY: a NULL source.
                let (rust, c) = unsafe {
                    (
                        obs_source_get_owner_mod_name(core::ptr::null()),
                        oracle_obs_source_get_owner_mod_name(core::ptr::null()),
                    )
                };
                assert!(rust.is_null() && c.is_null(), "step {step}: {op:?}");
            }
            Op::ModName(Some((id, has_module, name))) => {
                let mod_name = ptr(OWNERS[name]);
                // SAFETY: the fixture borrows the static ID and name, and is
                // freed below.
                unsafe {
                    let source =
                        oracle_source_owners_source_new(ptr(IDS[id]), has_module, mod_name);
                    let rust = obs_source_get_owner_mod_name(source);
                    let c = oracle_obs_source_get_owner_mod_name(source);
                    assert_eq!(
                        (rust == mod_name && !mod_name.is_null(), read(rust)),
                        (c == mod_name && !mod_name.is_null(), read(c)),
                        "step {step}: {op:?} in {ops:?}"
                    );
                    oracle_source_owners_source_free(source);
                }
            }
        }
    }
    // SAFETY: as at the start.
    unsafe {
        obs_source_owners_free();
        oracle_obs_source_owners_free();
    }
}

#[test]
fn characterized_cases_match_the_c() {
    use Op::*;
    // The cases of test_source_owner_registry.c, by index: owner_a (2),
    // script a (1) and b (2), NULL (0).
    run(&[
        Register(2, 1),
        Register(2, 2),
        Get(2),
        Register(2, 0),
        Get(2),
        ModName(Some((2, true, 1))),
        Register(2, 1),
        Get(2),
        Register(3, 0),
        Get(3),
        Register(1, 1),
        Register(0, 1),
        Get(1),
        Get(0),
        Register(4, 2),
        Get(2),
        Get(4),
        ModName(Some((4, false, 0))),
        ModName(Some((0, true, 2))),
        ModName(None),
        Free,
        Get(2),
        ModName(Some((2, true, 1))),
    ]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]
    #[test]
    fn random_sequences_match_the_c(ops in proptest::collection::vec(op(), 0..48)) {
        run(&ops);
    }
}
