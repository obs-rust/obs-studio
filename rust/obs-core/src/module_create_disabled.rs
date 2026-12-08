//! Safe Rust core for `obs_create_disabled_module` (`libobs/obs-module-create-disabled.c.h`,
//! #5642).
//!
//! Creates a disabled `obs_module_t` record without opening or initializing any
//! binary: zero-initializes a draft `struct obs_module`, duplicates `path`,
//! derives `file` from the duplicated `bin_path` and `mod_name` from `file`,
//! duplicates `data_path`, links `next` to the current
//! `obs->first_disabled_module`, records `load_state`, initializes the four
//! registration arrays (`sources`, `outputs`, `encoders`, `services`), loads
//! module metadata into the draft, clones the draft onto the `bmalloc` heap via
//! `bmemdup`, writes `*module`, prepends the new module to
//! `obs->first_disabled_module`, and returns `true`.
//!
//! Private `struct obs_module` and `struct obs_core` layouts remain behind thin
//! C adapters in `libobs/obs-module-create-disabled-fields.c.h`; Rust mirrors no
//! C struct layout.

/// Opaque operations required to construct and prepend a disabled `obs_module_t`.
pub trait DisabledModuleEnv {
    /// Stack-scoped zero-initialized `struct obs_module *` draft handle.
    type Draft: Copy;
    /// Heap-owned `obs_module_t *` handle (or NULL when empty).
    type Module: Copy;
    /// Caller's writable `obs_module_t **` output slot.
    type OutSlot: Copy;
    /// Borrowed input path (`const char *`, possibly NULL).
    type Path: Copy;
    /// Heap-allocated string (`char *`, possibly NULL) owned by the module.
    type OwnedStr: Copy;
    /// Borrowed file name pointer (`const char *`) pointing into `bin_path`.
    type FileName: Copy;
    /// `enum obs_module_load_state` value.
    type LoadState: Copy;

    /// Allocate a zero-initialized `struct obs_module` draft for the duration of
    /// `body`.
    fn with_zeroed_draft<F>(&mut self, body: F)
    where
        F: FnOnce(&mut Self, Self::Draft);

    /// Duplicate an input string with `bstrdup` (returns NULL for NULL input).
    fn dup_string(&mut self, value: Self::Path) -> Self::OwnedStr;

    /// Store `mod->bin_path = bin_path`.
    fn set_bin_path(&mut self, draft: Self::Draft, bin_path: Self::OwnedStr);

    /// Compute `obs_module_names_file_name(bin_path)` pointing into `bin_path`.
    fn file_name(&mut self, bin_path: Self::OwnedStr) -> Self::FileName;

    /// Store `mod->file = file`.
    fn set_file(&mut self, draft: Self::Draft, file: Self::FileName);

    /// Compute `get_module_name(file)` (`obs_module_names_module_name(file, get_module_extension())`).
    fn module_name(&mut self, file: Self::FileName) -> Self::OwnedStr;

    /// Store `mod->mod_name = mod_name`.
    fn set_mod_name(&mut self, draft: Self::Draft, mod_name: Self::OwnedStr);

    /// Store `mod->data_path = data_path`.
    fn set_data_path(&mut self, draft: Self::Draft, data_path: Self::OwnedStr);

    /// Read `obs->first_disabled_module`.
    fn first_disabled_module(&mut self) -> Self::Module;

    /// Store `mod->next = next`.
    fn set_next(&mut self, draft: Self::Draft, next: Self::Module);

    /// Store `mod->load_state = state`.
    fn set_load_state(&mut self, draft: Self::Draft, state: Self::LoadState);

    /// Initialize `mod->sources` with `da_init`.
    fn init_sources(&mut self, draft: Self::Draft);

    /// Initialize `mod->outputs` with `da_init`.
    fn init_outputs(&mut self, draft: Self::Draft);

    /// Initialize `mod->encoders` with `da_init`.
    fn init_encoders(&mut self, draft: Self::Draft);

    /// Initialize `mod->services` with `da_init`.
    fn init_services(&mut self, draft: Self::Draft);

    /// Populate `mod->metadata` via `obs_module_load_metadata(mod)`.
    fn load_metadata(&mut self, draft: Self::Draft);

    /// Clone `draft` onto the `bmalloc` heap via `bmemdup(mod, sizeof(*mod))`.
    fn clone_draft(&mut self, draft: Self::Draft) -> Self::Module;

    /// Write `*out = module`.
    fn store_output(&mut self, out: Self::OutSlot, module: Self::Module);

    /// Store `obs->first_disabled_module = module`.
    fn set_first_disabled_module(&mut self, module: Self::Module);
}

/// Construct a disabled module record in exact C order and prepend it to the
/// disabled module list. Always returns `true`.
pub fn create_disabled_module<E: DisabledModuleEnv>(
    env: &mut E,
    out: E::OutSlot,
    path: E::Path,
    data_path: E::Path,
    state: E::LoadState,
) -> bool {
    env.with_zeroed_draft(|env, draft| {
        let bin_path = env.dup_string(path);
        env.set_bin_path(draft, bin_path);
        let file = env.file_name(bin_path);
        env.set_file(draft, file);
        let mod_name = env.module_name(file);
        env.set_mod_name(draft, mod_name);
        let owned_data_path = env.dup_string(data_path);
        env.set_data_path(draft, owned_data_path);
        let prev = env.first_disabled_module();
        env.set_next(draft, prev);
        env.set_load_state(draft, state);

        env.init_sources(draft);
        env.init_outputs(draft);
        env.init_encoders(draft);
        env.init_services(draft);

        env.load_metadata(draft);

        let owned = env.clone_draft(draft);
        env.store_output(out, owned);
        env.set_first_disabled_module(owned);
    });
    true
}
