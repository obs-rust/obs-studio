//! `obs_find_data_file()` (#6207) over the private adapters of
//! `libobs/obs-find-data-file-fields.c.h` and the data path list of
//! `libobs/obs-data-paths-fields.c.h`. The host's libobs data directory
//! lookup, `check_path()`, the error log and the scratch string's free stay
//! C; the scratch `struct dstr` lives here, on this call's stack, as the
//! original's local does. What is asked, in which order, and when the search
//! ends is the safe core's ([`crate::find_data_file`]).
use core::ffi::c_char;
use core::ptr;

use obs_util::ffi::dstr::dstr;

use crate::find_data_file::{DataFiles, find};

unsafe extern "C" {
    fn obs_find_data_file_libobs(file: *const c_char) -> *mut c_char;
    fn obs_data_paths_count() -> usize;
    fn obs_find_data_file_check(file: *const c_char, index: usize, path: *mut dstr) -> bool;
    fn obs_find_data_file_log_missing(file: *const c_char);
    fn obs_find_data_file_free(path: *mut dstr);
}

/// One call's file and scratch string. Callers hold no lock, as in the
/// original: another thread's change of the list is outside its contract.
struct CoreFiles {
    file: *const c_char,
    path: dstr,
}

impl DataFiles for CoreFiles {
    type Found = *mut c_char;
    fn libobs(&mut self) -> Option<*mut c_char> {
        // SAFETY: the caller's file name, passed through as the original
        // does.
        let result = unsafe { obs_find_data_file_libobs(self.file) };
        (!result.is_null()).then_some(result)
    }
    fn count(&self) -> usize {
        // SAFETY: reads the list's length.
        unsafe { obs_data_paths_count() }
    }
    fn check(&mut self, index: usize) -> bool {
        // SAFETY: `index` is below the count just read; `path` is a valid
        // `dstr` (zeroed, or left by the previous check) that the adapter
        // may grow.
        unsafe { obs_find_data_file_check(self.file, index, &raw mut self.path) }
    }
    fn take(&mut self) -> *mut c_char {
        // The caller now owns the array, as the original's `path.array`.
        core::mem::replace(&mut self.path.array, ptr::null_mut())
    }
    fn log_missing(&mut self) {
        // SAFETY: the caller's file name, formatted with `%s` by the adapter.
        unsafe { obs_find_data_file_log_missing(self.file) }
    }
    fn free(&mut self) {
        // SAFETY: a valid `dstr`; the adapter frees and zeroes it.
        unsafe { obs_find_data_file_free(&raw mut self.path) }
    }
}

/// # Safety
/// `file` is a terminated string, as the original requires.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_find_data_file(file: *const c_char) -> *mut c_char {
    let mut files = CoreFiles {
        file,
        path: dstr {
            array: ptr::null_mut(),
            len: 0,
            capacity: 0,
        },
    };
    find(&mut files).unwrap_or(ptr::null_mut())
}
