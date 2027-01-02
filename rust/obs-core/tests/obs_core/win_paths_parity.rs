//! Tier 3. Compare the Windows module suffix and the exact bytes of each
//! built-in data path with the original C. No intentional differences.
#![cfg(windows)]

use std::ffi::{CStr, CString, c_char, c_uint};
use std::ptr;

use obs_core::ffi::win_paths as shim;
use obs_core::win_paths::find_libobs_data_file;
use obs_util::ffi::bmem::bfree;
use obs_util::platform::windows::host;
use proptest::prelude::*;

unsafe extern "C" {
    fn oracle_win_paths_extension() -> *const c_char;
    fn oracle_win_paths_find(file: *const c_char) -> *mut c_char;
    fn oracle_win_paths_probe(file: *const c_char, nth: c_uint, count: *mut c_uint) -> *mut c_char;
}

unsafe fn take(path: *mut c_char) -> Option<Vec<u8>> {
    if path.is_null() {
        return None;
    }
    // SAFETY: each successful lookup hands us one bmalloc-owned C string.
    let bytes = unsafe { CStr::from_ptr(path) }.to_bytes().to_vec();
    // SAFETY: the copy above no longer borrows the allocation.
    unsafe { bfree(path.cast()) };
    Some(bytes)
}

fn compare(file: Option<&CStr>) {
    let name = file.map_or(ptr::null(), CStr::as_ptr);
    // SAFETY: both callers accept NULL or a live C string and transfer
    // ownership of any result. dstr_cat appends nothing for NULL.
    unsafe {
        assert_eq!(
            take(shim::find_libobs_data_file(name)),
            take(oracle_win_paths_find(name)),
            "{file:?}"
        );
    }

    // The real file need not exist. Force a working-directory hit, an
    // executable-relative hit and a miss (there is no third probe).
    for nth in 1..=3 {
        let mut probes = 0;
        let actual = find_libobs_data_file(
            file.unwrap_or(c"").to_bytes(),
            |_| {
                probes += 1;
                probes == nth
            },
            |prefix| Some(host::executable_path_ptr(prefix)),
        );
        let mut count = 0;
        // SAFETY: the same name stays live and count is writable. The
        // oracle's thread-local probe only applies during this call.
        let expected = unsafe { take(oracle_win_paths_probe(name, nth, &mut count)) };
        assert_eq!((actual, probes), (expected, count), "{file:?} hit {nth}");
    }
}

#[test]
fn module_extension_matches_c() {
    // SAFETY: both functions return static, NUL-terminated strings.
    unsafe {
        assert_eq!(
            CStr::from_ptr(shim::get_module_extension()),
            CStr::from_ptr(oracle_win_paths_extension())
        );
    }
}

#[test]
fn builtin_paths_match_c() {
    compare(None);
    for file in [
        c"",
        c"default.effect",
        c"sub\\name",
        c"../ü/file",
        c"raw\xff",
    ] {
        compare(Some(file));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(obs_c_oracle::parity::cases(128)))]

    #[test]
    fn names_match_c(name in "[a-zA-Z0-9_. -]{0,48}") {
        let file = CString::new(name).unwrap();
        compare(Some(&file));
    }
}
