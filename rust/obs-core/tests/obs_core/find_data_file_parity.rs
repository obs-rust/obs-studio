//! Tier 3: the original extracted `obs_find_data_file()` (its first-hit rule
//! the original C one) versus the Rust export, on the production data path
//! list of `obs-data-paths-fields.c.h` and the real filesystem through
//! `check_path()` (oracle/find_data_file.c). The host's libobs data
//! directory is a recording stand-in answering a fixed string or NULL. Each
//! side runs from the same list; what a caller sees must match: the string
//! returned (or NULL), the libobs lookups and the pointer they were asked
//! for, the error and other log lines and the last error's text, the list
//! left and the allocations left once the result is freed.
//!
//! Cases: the C test's directories and files, every list of up to three
//! entries over an absent directory, two directories holding the probe, a
//! literal prefix, NULL and "", for each file and libobs answer, and
//! proptest lists. Excluded: another thread's change of the list and a NULL
//! file, outside the original's contract. No intentional differences.
//! Mutants show the probe catches a last-hit search, a search that skips
//! the libobs directory, a miss that does not log and a miss that does not
//! free the scratch string.
//!
//! The log handler is process-wide and so is `bnum_allocs`: any other test
//! in this binary that allocates moves it. Each test here re-runs itself
//! alone in a child process and measures there.
use core::ffi::{CStr, c_char};
use core::ptr;
use std::ffi::CString;
use std::path::PathBuf;
use std::sync::OnceLock;

use obs_core::ffi::find_data_file::obs_find_data_file;
use obs_util::ffi::dstr::dstr;
use proptest::prelude::*;

use super::data_paths_parity::LIST;

type Find = unsafe extern "C" fn(*const c_char) -> *mut c_char;

unsafe extern "C" {
    fn oracle_find_data_file_run(
        find: Option<Find>,
        answer: *const c_char,
        paths: *const *const c_char,
        count: usize,
        file: *const c_char,
        out: *mut c_char,
        size: usize,
    ) -> bool;
    fn obs_find_data_file_libobs(file: *const c_char) -> *mut c_char;
    fn obs_data_paths_count() -> usize;
    fn obs_find_data_file_check(file: *const c_char, index: usize, path: *mut dstr) -> bool;
    fn obs_find_data_file_log_missing(file: *const c_char);
    fn obs_find_data_file_free(path: *mut dstr);
}

const PROBE: &str = "obs_find_data_file_probe.txt";
const ONLY_SECOND: &str = "obs_find_data_file_second.txt";
const MISSING: &str = "obs_find_data_file_missing.txt";

/// The fixture directory (created once per process): `first/` holds the
/// probe, `second/` the probe and a file of its own.
fn root() -> &'static str {
    static ROOT: OnceLock<String> = OnceLock::new();
    ROOT.get_or_init(|| {
        let root: PathBuf =
            std::env::temp_dir().join(format!("obs_find_data_file_parity_{}", std::process::id()));
        for (dir, files) in [("first", &[PROBE][..]), ("second", &[PROBE, ONLY_SECOND])] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
            for file in files {
                std::fs::write(root.join(dir).join(file), dir).unwrap();
            }
        }
        format!("{}/", root.display())
    })
}

/// A list entry: `None` is NULL.
type Entry = Option<String>;

fn entries() -> Vec<Entry> {
    let root = root();
    vec![
        None,
        Some(String::new()),
        Some(format!("{root}absent/")),
        Some(format!("{root}first/")),
        Some(format!("{root}second/")),
        Some(format!("{root}first/obs_find_data_file_")),
    ]
}

/// Runs `test` alone in a child process. Returns true in the child, where
/// the caller measures.
fn isolated(test: &str) -> bool {
    const CHILD: &str = "OBS_FIND_DATA_FILE_ISOLATED";
    if std::env::var(CHILD).as_deref() == Ok(test) {
        return true;
    }
    let name = format!("{}::{test}", module_path!().split_once("::").unwrap().1);
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &name, "--test-threads=1", "--nocapture"])
        .env(CHILD, test)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "isolated {test} failed:\n{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("1 passed"), "isolated {test}:\n{stdout}");
    false
}

fn run(find: Option<Find>, answer: Option<&str>, paths: &[Entry], file: &str) -> String {
    let answer = answer.map(|a| CString::new(a).unwrap());
    let strings: Vec<Option<CString>> = paths
        .iter()
        .map(|p| p.as_ref().map(|p| CString::new(p.as_str()).unwrap()))
        .collect();
    let pointers: Vec<*const c_char> = strings
        .iter()
        .map(|s| s.as_ref().map_or(ptr::null(), |s| s.as_ptr()))
        .collect();
    let file = CString::new(file).unwrap();
    let mut out = vec![0 as c_char; 8192];
    let _guard = LIST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // SAFETY: arrays of `paths.len()` entries, terminated strings and a
    // buffer of its size; the lock keeps other runs off the list and the
    // log handler.
    let fits = unsafe {
        oracle_find_data_file_run(
            find,
            answer.as_ref().map_or(ptr::null(), |a| a.as_ptr()),
            pointers.as_ptr(),
            pointers.len(),
            file.as_ptr(),
            out.as_mut_ptr(),
            out.len(),
        )
    };
    assert!(fits);
    // SAFETY: the oracle terminated it.
    unsafe { CStr::from_ptr(out.as_ptr()) }
        .to_string_lossy()
        .into_owned()
}

fn check(answer: Option<&str>, paths: &[Entry], file: &str) -> String {
    let rust = run(Some(obs_find_data_file), answer, paths, file);
    assert_eq!(
        rust,
        run(None, answer, paths, file),
        "{answer:?} {paths:?} {file}"
    );
    rust
}

fn differs(find: Find, answer: Option<&str>, paths: &[Entry], file: &str) -> bool {
    run(Some(find), answer, paths, file) != run(None, answer, paths, file)
}

#[test]
fn c_test_cases() {
    if !isolated("c_test_cases") {
        return;
    }
    let root = root();
    let first = format!("{root}first/");
    let second = format!("{root}second/");
    let absent = format!("{root}absent/");
    // Ordered first hit.
    let seen = check(
        None,
        &[Some(absent), Some(first.clone()), Some(second.clone())],
        PROBE,
    );
    assert!(seen.starts_with(&format!("={first}{PROBE}\n")), "{seen}");
    assert!(seen.contains("errors 0 others 0\n"), "{seen}");
    assert!(seen.ends_with("allocs 0\n"), "{seen}");
    // A miss logs once and leaves no allocation.
    let seen = check(None, &[Some(first.clone()), Some(second.clone())], MISSING);
    assert!(seen.starts_with("<null>\n"), "{seen}");
    assert!(seen.contains("errors 1 others 0\n"), "{seen}");
    assert!(seen.contains(&format!(
        "last Failed to find file '{MISSING}' in libobs data directory\n"
    )));
    assert!(seen.ends_with("allocs 0\n"), "{seen}");
    // A literal prefix.
    let seen = check(
        None,
        &[Some(format!("{first}obs_find_data_file_"))],
        "probe.txt",
    );
    assert!(seen.starts_with(&format!("={first}{PROBE}\n")), "{seen}");
    // The libobs directory first.
    let seen = check(Some("builtin/default.effect"), &[Some(second)], PROBE);
    assert!(seen.starts_with("=builtin/default.effect\nlibobs 1 same\n"));
}

#[test]
fn every_short_list() {
    if !isolated("every_short_list") {
        return;
    }
    let entries = entries();
    let files = [PROBE, ONLY_SECOND, MISSING, "probe.txt", ""];
    let answers = [None, Some("builtin/x")];
    let mut list: Vec<Entry> = Vec::new();
    fn walk(list: &mut Vec<Entry>, entries: &[Entry], files: &[&str], answers: &[Option<&str>]) {
        for file in files {
            for answer in answers {
                check(*answer, list, file);
            }
        }
        if list.len() == 3 {
            return;
        }
        for entry in entries {
            list.push(entry.clone());
            walk(list, entries, files, answers);
            list.pop();
        }
    }
    walk(&mut list, &entries, &files, &answers);
}

fn empty_dstr() -> dstr {
    dstr {
        array: ptr::null_mut(),
        len: 0,
        capacity: 0,
    }
}

unsafe extern "C" fn last_hit(file: *const c_char) -> *mut c_char {
    // SAFETY: the oracle's adapters and list, under the run lock.
    unsafe {
        let result = obs_find_data_file_libobs(file);
        if !result.is_null() {
            return result;
        }
        let mut path = empty_dstr();
        for index in (0..obs_data_paths_count()).rev() {
            if obs_find_data_file_check(file, index, &raw mut path) {
                return path.array;
            }
        }
        obs_find_data_file_log_missing(file);
        obs_find_data_file_free(&raw mut path);
        ptr::null_mut()
    }
}

/// The real search with its parts chosen: the libobs directory asked, the
/// miss logged, the scratch string freed.
///
/// # Safety
/// As [`last_hit`].
unsafe fn search(file: *const c_char, libobs: bool, log: bool, free: bool) -> *mut c_char {
    // SAFETY: the oracle's adapters and list, under the run lock.
    unsafe {
        if libobs {
            let result = obs_find_data_file_libobs(file);
            if !result.is_null() {
                return result;
            }
        }
        let mut path = empty_dstr();
        let mut index = 0;
        while index < obs_data_paths_count() {
            if obs_find_data_file_check(file, index, &raw mut path) {
                return path.array;
            }
            index += 1;
        }
        if log {
            obs_find_data_file_log_missing(file);
        }
        if free {
            obs_find_data_file_free(&raw mut path);
        }
        ptr::null_mut()
    }
}
unsafe extern "C" fn skips_libobs(file: *const c_char) -> *mut c_char {
    // SAFETY: as `search`.
    unsafe { search(file, false, true, true) }
}
unsafe extern "C" fn no_log(file: *const c_char) -> *mut c_char {
    // SAFETY: as `search`.
    unsafe { search(file, true, false, true) }
}
unsafe extern "C" fn no_free(file: *const c_char) -> *mut c_char {
    // SAFETY: as `search`.
    unsafe { search(file, true, true, false) }
}
unsafe extern "C" fn faithful(file: *const c_char) -> *mut c_char {
    // SAFETY: as `search`.
    unsafe { search(file, true, true, true) }
}

#[test]
fn mutants_are_caught() {
    if !isolated("mutants_are_caught") {
        return;
    }
    let root = root();
    let both = [
        Some(format!("{root}first/")),
        Some(format!("{root}second/")),
    ];
    assert!(differs(last_hit, None, &both, PROBE));
    assert!(differs(skips_libobs, Some("builtin/x"), &both, PROBE));
    assert!(differs(no_log, None, &both, MISSING));
    assert!(differs(no_free, None, &both, MISSING));
    assert!(!differs(faithful, None, &both, PROBE));
    assert!(!differs(faithful, Some("builtin/x"), &both, MISSING));
    assert!(!differs(faithful, None, &both, MISSING));
}

#[test]
fn any_list() {
    if !isolated("any_list") {
        return;
    }
    proptest!(|(
        picks in proptest::collection::vec(0usize..6, 0..6),
        file in 0usize..4,
        answer in any::<bool>(),
    )| {
        let entries = entries();
        let list: Vec<Entry> = picks.into_iter().map(|i| entries[i].clone()).collect();
        let file = [PROBE, ONLY_SECOND, MISSING, "probe.txt"][file];
        check(answer.then_some("builtin/y"), &list, file);
    });
}
