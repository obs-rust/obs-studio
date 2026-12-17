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
pub fn load_core_modules<H: Host>(host: &mut H) {
    let bin_template = host.bin_template();
    let core_bin_path = host.abs_path(bin_template);
    let data_template = host.data_template();
    let core_data_path = host.abs_path(data_template);

    let mut i = 0;
    while i < host.module_count() {
        let name = host.module_name(i);
        let bin_path = host.init_copy(core_bin_path);
        let data_path = host.init_copy(core_data_path);
        host.replace_module(bin_path, name);
        host.replace_module(data_path, name);
        host.forward_slashes(bin_path);
        host.forward_slashes(data_path);

        let found = host.find(bin_path, data_path, name);

        host.free_path(bin_path);
        host.free_path(data_path);

        if !found {
            host.log_failed(name);
            break;
        }
        i += 1;
    }

    host.free_abs_path(core_bin_path);
    host.free_abs_path(core_data_path);
}
