//! Module teardown, from `libobs/obs-module-free.c.h` (#6361).
//!
//! [`free_module`] is `free_module`: a NULL module is a no-op. A module with
//! a loaded library first frees its locale (when it has a `free_locale`
//! callback), then unloads (only when `loaded` and it has `unload`); the
//! library itself is never closed. The module is unlinked from the enabled
//! list when its load state is enabled and from the disabled list otherwise
//! (any position, or not at all when absent). Its storage is then released in
//! the C's order: name, binary and data paths, the source, output, encoder and
//! service id lists, the metadata when present, and the module.

/// Host fields and operations behind `free_module`.
pub trait ModuleFreeEnv {
    /// A non-NULL `struct obs_module *`.
    type Module: Copy + PartialEq;

    /// `mod->module != NULL`.
    fn has_library(&mut self, module: Self::Module) -> bool;
    /// `mod->free_locale != NULL`.
    fn has_free_locale(&mut self, module: Self::Module) -> bool;
    /// `mod->free_locale()`.
    fn free_locale(&mut self, module: Self::Module);
    /// `mod->loaded`.
    fn loaded(&mut self, module: Self::Module) -> bool;
    /// `mod->unload != NULL`.
    fn has_unload(&mut self, module: Self::Module) -> bool;
    /// `mod->unload()`.
    fn unload(&mut self, module: Self::Module);
    /// `mod->load_state == OBS_MODULE_ENABLED`.
    fn enabled(&mut self, module: Self::Module) -> bool;
    /// `obs->first_module` (`enabled`) or `obs->first_disabled_module`.
    fn first(&mut self, enabled: bool) -> Option<Self::Module>;
    /// Store `obs->first_module` (`enabled`) or `obs->first_disabled_module`.
    fn set_first(&mut self, enabled: bool, module: Option<Self::Module>);
    /// `mod->next`.
    fn next(&mut self, module: Self::Module) -> Option<Self::Module>;
    /// Store `mod->next`.
    fn set_next(&mut self, module: Self::Module, next: Option<Self::Module>);
    /// `bfree` one owned path.
    fn release_path(&mut self, module: Self::Module, path: Path);
    /// `bfree` every id of one registration list, then `da_free` it.
    fn release_list(&mut self, module: Self::Module, list: List);
    /// `mod->metadata != NULL`.
    fn has_metadata(&mut self, module: Self::Module) -> bool;
    /// `free_module_metadata(mod->metadata)`, then `bfree` it.
    fn release_metadata(&mut self, module: Self::Module);
    /// `bfree(mod)`.
    fn release(&mut self, module: Self::Module);
}

/// An owned path of `struct obs_module`, numbered as the C adapter takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Path {
    /// `mod_name`.
    Name = 0,
    /// `bin_path`.
    Binary = 1,
    /// `data_path`.
    Data = 2,
}

/// A registration id list of `struct obs_module`, numbered as the C adapter
/// takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum List {
    /// `sources`.
    Sources = 0,
    /// `outputs`.
    Outputs = 1,
    /// `encoders`.
    Encoders = 2,
    /// `services`.
    Services = 3,
}

/// `free_module`.
pub fn free_module<E: ModuleFreeEnv>(env: &mut E, module: Option<E::Module>) {
    let _ = (env, module);
    todo!("#6361 GREEN")
}
