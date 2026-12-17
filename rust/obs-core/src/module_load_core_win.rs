//! The Windows core module loader, from
//! `libobs/obs-core-modules-loader-win.c.h` (#7073).
//!
//! [`load_core_modules`] is the Windows `load_core_modules`: it resolves the
//! two `../../core/...` templates once, then walks `obs_core_modules[]` in
//! table order. Each module's name replaces `%module%` in both paths, the
//! backslashes `os_get_abs_path_ptr` leaves on Windows become forward
//! slashes, and the host finds the module. The walk stops at the first
//! module the host cannot find, after one `LOG_ERROR`, as the C `break`
//! does; both absolute paths are released once at the end.

/// Host state and operations behind the Windows `load_core_modules`.
pub trait Host {
    /// A module path template, as the host holds it.
    type Template: Copy;
    /// An absolute path (`os_get_abs_path_ptr`), released by
    /// [`Host::free_abs_path`].
    type AbsPath: Copy;
    /// A `struct dstr` the walk owns, released by [`Host::free_path`].
    type Path: Copy;
    /// A module name from `obs_core_modules[]`.
    type Name: Copy;

    /// `core_module_bin`: `../../core/%module%/%module%`.
    fn bin_template(&self) -> Self::Template;
    /// `core_module_data`: `../../core/%module%/data`.
    fn data_template(&self) -> Self::Template;
    /// `os_get_abs_path_ptr(template)`.
    fn abs_path(&mut self, template: Self::Template) -> Self::AbsPath;
    /// `dstr_init_copy(path, source)`.
    fn init_copy(&mut self, source: Self::AbsPath) -> Self::Path;
    /// `dstr_replace(path, "%module%", name)`.
    fn replace_module(&mut self, path: Self::Path, name: Self::Name);
    /// `dstr_replace(path, "\\", "/")`.
    fn forward_slashes(&mut self, path: Self::Path);
    /// `dstr_free(path)`.
    fn free_path(&mut self, path: Self::Path);
    /// `obs_core_modules_count`, read again by every loop check.
    fn module_count(&mut self) -> usize;
    /// `obs_core_modules[index]`.
    fn module_name(&mut self, index: usize) -> Self::Name;
    /// `find_core_module` with the `struct obs_runtime_module_info` the C
    /// builds: the two paths, `OBS_MODULE_TYPE_CORE` and the name.
    fn find(&mut self, binary: Self::Path, data: Self::Path, name: Self::Name) -> bool;
    /// `blog(LOG_ERROR, "Failed to load core module %s", name)`.
    fn log_failed(&mut self, name: Self::Name);
    /// `bfree(path)` of an absolute path.
    fn free_abs_path(&mut self, path: Self::AbsPath);
}

/// The Windows `load_core_modules`.
pub fn load_core_modules<H: Host>(_host: &mut H) {
    todo!()
}
