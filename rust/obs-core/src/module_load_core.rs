//! Core module loading, from `libobs/obs-module-load-core.c.h` (#6356).
//!
//! [`load_core_modules`] is `obs_load_core_modules`: a cached success returns
//! at once; otherwise every core module is loaded through the platform
//! loader and `load_all_callback`, and the result,
//! [`module_load_rules::core_loaded`] of the failure count, is cached and
//! returned, so a failed call is retried by the next one.
//!
//! [`find_core_module`] is `find_core_module`: it names the module after its
//! binary's file name (written back to the caller's info whatever the type),
//! refuses a module type that is not core with the C's warning, and otherwise
//! looks the module up by that name with the host's module extension.

use crate::module_load_rules;

/// Host state and operations behind `obs_load_core_modules`.
pub trait CoreLoader {
    /// Read `obs->core_modules_loaded`.
    fn loaded(&mut self) -> bool;
    /// Load every core module (`load_core_modules(load_all_callback, &error)`)
    /// and return `error.fail_count`, the failure accumulator released.
    fn load_all(&mut self) -> usize;
    /// Store `obs->core_modules_loaded`.
    fn set_loaded(&mut self, loaded: bool);
}

/// `obs_load_core_modules`: the cached success, or load and cache the result.
pub fn load_core_modules<L: CoreLoader>(loader: &mut L) -> bool {
    if loader.loaded() {
        return true;
    }
    let fail_count = loader.load_all();
    let loaded = module_load_rules::core_loaded(fail_count);
    loader.set_loaded(loaded);
    loaded
}

/// Host operations behind `find_core_module`.
pub trait CoreFinder {
    /// A path or name as the host holds it.
    type Text: Copy;
    /// `obs_module_names_file_name(binary)`.
    fn file_name(&mut self, binary: Self::Text) -> Self::Text;
    /// Store `info->name = name`.
    fn set_name(&mut self, name: Self::Text);
    /// Log `Module %s is not a core module, and must be loaded with the
    /// plugin loader.` at `LOG_WARNING`.
    fn warn_not_core(&mut self, name: Self::Text);
    /// `get_module_extension()`.
    fn extension(&mut self) -> Self::Text;
    /// `obs_module_names_find_core(binary, name, data, type, ext, callback,
    /// data)`, with the caller's callback and parameter.
    fn find(
        &mut self,
        binary: Self::Text,
        name: Self::Text,
        data: Self::Text,
        module_type: u32,
        ext: Self::Text,
    ) -> bool;
}

/// The caller's `struct obs_runtime_module_info` fields `find_core_module`
/// reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModuleInfo<T> {
    pub binary: T,
    pub data: T,
    pub module_type: u32,
}

/// `find_core_module`: name the module, refuse a type that is not core, find
/// it by name.
pub fn find_core_module<F: CoreFinder>(finder: &mut F, info: ModuleInfo<F::Text>) -> bool {
    let name = finder.file_name(info.binary);
    finder.set_name(name);
    if !module_load_rules::is_core(info.module_type) {
        finder.warn_not_core(name);
        return false;
    }
    let ext = finder.extension();
    finder.find(info.binary, name, info.data, info.module_type, ext)
}
