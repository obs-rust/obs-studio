//! Safe core of `libobs/obs-find-data-file.c.h`: `obs_find_data_file()`
//! (#6207), the lookup of a libobs data file.
//!
//! The host's libobs data directory is asked first (`find_libobs_data_file()`
//! in `obs-nix.c.h`, `obs-windows.c.h` or `obs-cocoa.m.h`) and its string
//! returned on a hit. Otherwise each added data path (`obs_add_data_path()`)
//! is tried in order, the count read before each try, by building
//! `path + file` in one scratch string and asking whether it exists
//! (`check_path()`); the first hit hands the scratch string to the caller.
//! On a total miss an error is logged, the scratch string freed and NULL
//! returned. Each stop is the first-hit rule of
//! [`crate::core_setup_rules::data_file_found`].
//!
//! The host lookup, the list and its strings, the scratch string, the probe,
//! the log and the allocations stay in C behind [`DataFiles`]; this module
//! decides what is asked, in which order, and when the search ends.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use crate::core_setup_rules::data_file_found;

/// One `obs_find_data_file(file)` call's view of libobs: `file` is fixed for
/// the call and known to the implementation.
pub trait DataFiles {
    /// A string the caller owns (`char *`, freed with `bfree`).
    type Found;
    /// `find_libobs_data_file(file)`: the libobs data directory's answer.
    fn libobs(&mut self) -> Option<Self::Found>;
    /// `core_module_paths.num`, read before each try.
    fn count(&self) -> usize;
    /// `check_path(file, core_module_paths.array[index].array, &path)`: the
    /// scratch string set to the entry followed by `file`, and whether that
    /// file exists.
    fn check(&mut self, index: usize) -> bool;
    /// `path.array`: the scratch string, handed to the caller.
    fn take(&mut self) -> Self::Found;
    /// `blog(LOG_ERROR, "Failed to find file '%s' in libobs data directory",
    /// file)`.
    fn log_missing(&mut self);
    /// `dstr_free(&path)`.
    fn free(&mut self);
}

/// `obs_find_data_file(file)`: the libobs data directory's string, else the
/// first added path's scratch string whose file exists, else `None` after
/// the error log and the scratch string's free.
pub fn find<D: DataFiles>(files: &mut D) -> Option<D::Found> {
    let result = files.libobs();
    if data_file_found(result.is_some()) {
        return result;
    }

    let mut index = 0;
    while index < files.count() {
        if data_file_found(files.check(index)) {
            return Some(files.take());
        }
        index = index.wrapping_add(1);
    }

    files.log_missing();
    files.free();
    None
}
