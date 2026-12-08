//! Plugin loading orchestration for `obs_load_plugins`, from
//! `libobs/obs-module-load-plugins.c.h`.
//!
//! Initializes a zeroed failure accumulator, reads the search path and module
//! type from `obs_runtime_module_info`, queries the host module extension,
//! invokes module discovery with `load_all_callback`, writes the failure count
//! and semicolon-split failed module names (omitting empty segments) to
//! `obs_module_failure_info`, and frees the accumulator's string buffer.

/// Delimiter separating failed module names in `fail_info.fail_modules`.
pub const FAILURE_DELIMITER: u8 = b';';

/// `strlist_split(..., ';', false)` omits empty segments.
pub const INCLUDE_EMPTY_FAILURES: bool = false;

/// Search specification extracted from `obs_runtime_module_info`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchSpec<Path, Type> {
    pub binary: Path,
    pub data: Path,
    pub module_type: Type,
}

/// Host operations backing `obs_load_plugins`.
pub trait Loader {
    type Info: Copy;
    type Error: Copy;
    type Path: Copy;
    type Type: Copy;
    type Extension: Copy;
    type Failure: Copy;
    type FailedText: Copy;
    type FailedList: Copy;

    /// Run `body` with a fresh zero-initialized failure accumulator.
    fn with_failure<F: FnOnce(&mut Self, Self::Failure)>(&mut self, body: F);
    /// Read `info->path_info.binary`, `info->path_info.data`, and `info->type`.
    fn read_info(&mut self, info: Self::Info) -> SearchSpec<Self::Path, Self::Type>;
    /// Query the host's module file extension (`get_module_extension()`).
    fn module_extension(&mut self) -> Self::Extension;
    /// Discover and load modules into `failure` (`obs_module_paths_find` with
    /// `obs_host_add_module_extension` and `load_all_callback`).
    fn find_and_load(
        &mut self,
        spec: SearchSpec<Self::Path, Self::Type>,
        ext: Self::Extension,
        failure: Self::Failure,
    );
    /// Read `failure.fail_count`.
    fn failure_count(&mut self, failure: Self::Failure) -> usize;
    /// Store `error->count = count`.
    fn set_error_count(&mut self, error: Self::Error, count: usize);
    /// Borrow `failure.fail_modules.array`.
    fn failure_modules_text(&mut self, failure: Self::Failure) -> Self::FailedText;
    /// Split the accumulated failed-module names (`strlist_split`).
    fn split_failed_modules(
        &mut self,
        text: Self::FailedText,
        delimiter: u8,
        include_empty: bool,
    ) -> Self::FailedList;
    /// Store `error->failed_modules = list`.
    fn set_error_failed_modules(&mut self, error: Self::Error, list: Self::FailedList);
    /// Release `failure.fail_modules` (`dstr_free`).
    fn free_failure_modules(&mut self, failure: Self::Failure);
}

/// Load plugins described by `info` and populate `error` with the failure
/// count and semicolon-split module list, freeing the temporary accumulator
/// after splitting.
pub fn load_plugins<L: Loader>(loader: &mut L, info: L::Info, error: L::Error) {
    loader.with_failure(|loader, failure| {
        let spec = loader.read_info(info);
        let ext = loader.module_extension();
        loader.find_and_load(spec, ext, failure);
        let count = loader.failure_count(failure);
        loader.set_error_count(error, count);
        let text = loader.failure_modules_text(failure);
        let failed = loader.split_failed_modules(text, FAILURE_DELIMITER, INCLUDE_EMPTY_FAILURES);
        loader.set_error_failed_modules(error, failed);
        loader.free_failure_modules(failure);
    });
}
