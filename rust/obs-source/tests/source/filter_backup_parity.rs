//! Tier 3 runs the C reference and Rust shim over real private source layouts.
//! The seams supply metadata, count references and check the lock: held for
//! every reference, free for every save and release (#7921). Tier 2 uses real
//! plugins.
//! No intentional differences or excluded valid inputs. No ABI structs are copied.
use core::ffi::{CStr, c_void};
use obs_data::ffi::obs_data::{
    obs_data_array_count, obs_data_array_item, obs_data_array_release, obs_data_get_json,
    obs_data_release,
};
use obs_source::ffi::source_filter_backup::obs_source_backup_filters as backup;
use obs_util::ffi::base::{base_get_log_handler, base_set_log_handler};
use proptest::prelude::*;

type Backup = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type GetLog = unsafe extern "C" fn(*mut *mut c_void, *mut *mut c_void);
type SetLog = unsafe extern "C" fn(*mut c_void, *mut c_void);
unsafe extern "C" {
    fn oracle_filter_backup_new(values: *const u8, count: usize, change: u32) -> *mut c_void;
    fn oracle_filter_backup_healthy(source: *mut c_void, saves: usize, count: usize) -> bool;
    fn oracle_filter_backup_free(source: *mut c_void) -> bool;
    fn oracle_obs_source_backup_filters(source: *mut c_void) -> *mut c_void;
    fn oracle_filter_backup_logs(backup: Backup, get: GetLog, set: SetLog) -> bool;
}

/// `oracle/source_filter_backup.c`'s `ORACLE_FILTER_BACKUP_NO_REF`.
const NO_REF: u8 = 253;
/// Its `ORACLE_FILTER_BACKUP_NULL_SAVE`.
const NULL_SAVE: u8 = 254;

/// What the first save does to the list: its `enum backup_change`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
enum Change {
    None,
    Grow,
    Shrink,
    SwapEnds,
    Clear,
}
const CHANGES: [Change; 5] = [
    Change::None,
    Change::Grow,
    Change::Shrink,
    Change::SwapEnds,
    Change::Clear,
];

struct Fixture(*mut c_void);
impl Fixture {
    fn new(values: &[u8], change: Change) -> Self {
        // SAFETY: the oracle copies at most 16 bytes into a fully initialized fixture.
        let fixture =
            Self(unsafe { oracle_filter_backup_new(values.as_ptr(), values.len(), change as u32) });
        assert!(!fixture.0.is_null());
        fixture
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        // SAFETY: owns the allocation and its mutex, with no outstanding source users.
        assert!(unsafe { oracle_filter_backup_free(self.0) });
    }
}

struct Array(*mut c_void);
impl Drop for Array {
    fn drop(&mut self) {
        // SAFETY: owns one array reference returned by backup.
        unsafe { obs_data_array_release(self.0) }
    }
}
struct Item(*mut c_void);
impl Drop for Item {
    fn drop(&mut self) {
        // SAFETY: owns the item reference returned by obs_data_array_item.
        unsafe { obs_data_release(self.0) }
    }
}
impl Array {
    fn count(&self) -> usize {
        // SAFETY: array remains live through this borrow.
        unsafe { obs_data_array_count(self.0) }
    }
    fn item(&self, index: usize) -> Item {
        // SAFETY: callers use an in-bounds index in a live array.
        let item = Item(unsafe { obs_data_array_item(self.0, index) });
        assert!(!item.0.is_null());
        item
    }
}
impl Item {
    fn refs(&self) -> usize {
        // SAFETY: the item is a live object from obs-data.
        unsafe { obs_data::ffi::obs_data::ref_count_for_tests(self.0) }
    }
    fn json(&self) -> String {
        // SAFETY: the item owns the JSON string until its next mutation or release;
        // copy it immediately, while the item is still live.
        unsafe {
            CStr::from_ptr(obs_data_get_json(self.0))
                .to_str()
                .unwrap()
                .to_owned()
        }
    }
}

fn check(values: &[u8], change: Change) {
    let r = Fixture::new(values, change);
    let c = Fixture::new(values, change);
    // SAFETY: both fixtures have real source layouts, live mutexes and bounded lists.
    let (rust, original) = unsafe {
        (
            Array(backup(r.0)),
            Array(oracle_obs_source_backup_filters(c.0)),
        )
    };
    assert!(!rust.0.is_null());
    assert!(!original.0.is_null());
    // The list as it was: a change during the first save adds and drops nothing.
    let of = |wanted| values.iter().filter(|&&value| value == wanted).count();
    let saves = values.len() - of(NO_REF);
    // A filter whose save gives NULL is passed to the push, which skips it.
    let count = saves - of(NULL_SAVE);
    let left = match change {
        _ if saves == 0 => values.len(),
        Change::None | Change::SwapEnds => values.len(),
        Change::Grow => (values.len() + 1).min(16),
        Change::Shrink => values.len() - 1,
        Change::Clear => 0,
    };
    assert_eq!(rust.count(), count);
    assert_eq!(original.count(), count);
    // SAFETY: observers only inspect live fixtures and check the mutex is unlocked.
    unsafe {
        assert!(oracle_filter_backup_healthy(r.0, saves, left));
        assert!(oracle_filter_backup_healthy(c.0, saves, left));
    }
    // Saved objects must remain usable after all their source storage is freed.
    drop(r);
    drop(c);
    for i in 0..count {
        let (item_r, item_c) = (rust.item(i), original.item(i));
        assert_eq!(item_r.json(), item_c.json());
        // The array and this item hold the only references: each save's own
        // reference was released after the push.
        assert_eq!(item_r.refs(), 2);
        assert_eq!(item_c.refs(), 2);
    }
    if count != 0 {
        let held_r = rust.item(0);
        let held_c = original.item(0);
        drop(rust);
        drop(original);
        assert_eq!(held_r.json(), held_c.json());
    }
}

#[test]
fn empty_singleton_disabled_order_duplicates_null_saves_and_list_changes() {
    for values in [
        &[][..],
        &[0],
        &[1],
        &[3, 2, 1],
        &[255, 0, 255],
        &[7; 16],
        &[NULL_SAVE],
        &[1, NULL_SAVE, 2],
        &[NULL_SAVE; 16],
        &[NO_REF],
        &[1, NO_REF, 2],
    ] {
        for change in CHANGES {
            check(values, change);
        }
    }
}

#[test]
fn null_diagnostics_match_c() {
    if !crate::output::isolated(concat!(module_path!(), "::null_diagnostics_match_c")) {
        return;
    }
    // SAFETY: isolated child exclusively owns the log handler, which C restores.
    assert!(unsafe {
        oracle_filter_backup_logs(backup, base_get_log_handler, base_set_log_handler)
    });
}

#[test]
fn repeated_backups_release_temporary_references() {
    if !crate::output::isolated(concat!(
        module_path!(),
        "::repeated_backups_release_temporary_references"
    )) {
        return;
    }
    for implementation in [backup as Backup, oracle_obs_source_backup_filters as Backup] {
        let fixture = Fixture::new(&[3, 2, 1], Change::None);
        // SAFETY: fixture remains live, each returned array owns a reference.
        drop(Array(unsafe { implementation(fixture.0) }));
        // SAFETY: this isolated child is the only user of allocation accounting.
        let baseline = unsafe { obs_util::ffi::bmem::bnum_allocs() };
        for _ in 0..4 {
            // SAFETY: the source and its list/mutex remain live for every call.
            let array = Array(unsafe { implementation(fixture.0) });
            assert_eq!(array.count(), 3);
            drop(array);
            // SAFETY: no other test runs in this isolated allocation-counter probe.
            assert_eq!(unsafe { obs_util::ffi::bmem::bnum_allocs() }, baseline);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(128),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn arbitrary_filter_lists_match_c(values in prop::collection::vec(any::<u8>(), 0..=16), change in prop::sample::select(CHANGES.to_vec())) {
        check(&values, change);
    }
}
