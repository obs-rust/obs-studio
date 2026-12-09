//! Opening a module, from `libobs/obs-module-open.c.h` (#6365).
//!
//! [`open_module`] is `obs_open_module`, run on a zeroed draft
//! `struct obs_module` the host keeps on its stack. A missing output slot,
//! path or core is `MODULE_ERROR`; a path the host always skips is
//! `MODULE_HARDCODED_SKIP`. Otherwise it logs the separator and opens the
//! library: a library that does not open is logged and `MODULE_FAILED_TO_OPEN`.
//! The three required exports are looked up in order, and the first missing
//! one is logged and `MODULE_MISSING_EXPORTS`; then the eight optional ones.
//! A module built against a newer major or minor libobs is logged and
//! `MODULE_INCOMPATIBLE_VER`. None of these failures closes the library.
//!
//! On success the draft takes its binary path, file and module names and data
//! path, links in front of the enabled list as enabled, gets empty
//! registration lists, logs its file, loads its metadata and is copied to the
//! heap; the copy is stored for the caller and becomes the list head, is
//! handed to the module's `obs_module_set_pointer` and, when the module has
//! one, `obs_module_set_locale` gets the core's locale.

use crate::module_load_rules::{
    MODULE_ERROR, MODULE_FAILED_TO_OPEN, MODULE_HARDCODED_SKIP, MODULE_INCOMPATIBLE_VER,
    MODULE_MISSING_EXPORTS, MODULE_SUCCESS, arg_missing, export_missing, version_ok, version_word,
};

/// A module export `obs_open_module` looks up, numbered as the C adapter
/// takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Export {
    /// `obs_module_load` (required).
    Load = 0,
    /// `obs_module_set_pointer` (required).
    SetPointer = 1,
    /// `obs_module_ver` (required).
    Ver = 2,
    /// `obs_module_unload`.
    Unload = 3,
    /// `obs_module_post_load`.
    PostLoad = 4,
    /// `obs_module_set_locale`.
    SetLocale = 5,
    /// `obs_module_free_locale`.
    FreeLocale = 6,
    /// `obs_module_name`.
    Name = 7,
    /// `obs_module_description`.
    Description = 8,
    /// `obs_module_author`.
    Author = 9,
    /// `obs_module_get_string`.
    GetString = 10,
}

impl Export {
    /// The three exports a module must have, in lookup order.
    pub const REQUIRED: [Self; 3] = [Self::Load, Self::SetPointer, Self::Ver];
    /// The optional exports, in lookup order.
    pub const OPTIONAL: [Self; 8] = [
        Self::Unload,
        Self::PostLoad,
        Self::SetLocale,
        Self::FreeLocale,
        Self::Name,
        Self::Description,
        Self::Author,
        Self::GetString,
    ];

    /// The symbol name the library exports.
    #[must_use]
    pub fn symbol(self) -> &'static core::ffi::CStr {
        match self {
            Self::Load => c"obs_module_load",
            Self::SetPointer => c"obs_module_set_pointer",
            Self::Ver => c"obs_module_ver",
            Self::Unload => c"obs_module_unload",
            Self::PostLoad => c"obs_module_post_load",
            Self::SetLocale => c"obs_module_set_locale",
            Self::FreeLocale => c"obs_module_free_locale",
            Self::Name => c"obs_module_name",
            Self::Description => c"obs_module_description",
            Self::Author => c"obs_module_author",
            Self::GetString => c"obs_module_get_string",
        }
    }
}

/// A line `obs_open_module` logs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Log {
    /// `LOG_DEBUG` `---------------------------------`.
    Separator,
    /// `LOG_WARNING` `Module '%s' not loaded`, with the path.
    NotLoaded,
    /// `LOG_DEBUG` `Required module function '%s' in module '%s' not found,
    /// loading of module failed`, with the export and the path.
    MissingExport(Export),
    /// `LOG_WARNING` `Module '%s' compiled with newer libobs %d.%d`, with the
    /// path and the module's major and minor version.
    Newer(u32),
    /// `LOG_DEBUG` `Loading module: %s`, with the draft's file name.
    Loading,
}

/// Host fields and operations behind `obs_open_module`, for one call: the
/// caller's output slot, path and data path are the host's.
pub trait ModuleOpenEnv {
    /// The draft `struct obs_module *` on the host's stack.
    type Draft: Copy;
    /// The heap `obs_module_t *` the draft is copied to.
    type Module: Copy;

    /// `module != NULL`.
    fn has_output(&mut self) -> bool;
    /// `path != NULL`.
    fn has_path(&mut self) -> bool;
    /// `obs != NULL`.
    fn core_live(&mut self) -> bool;
    /// `obs_host_skip_module(path)`.
    fn skip(&mut self) -> bool;
    /// Run `body` on a zeroed `struct obs_module` on the host's stack.
    fn with_draft(&mut self, body: &mut dyn FnMut(&mut Self, Self::Draft));
    /// Log one line.
    fn log(&mut self, draft: Self::Draft, line: Log);
    /// `mod->module = os_dlopen(path)`; whether it opened.
    fn open(&mut self, draft: Self::Draft) -> bool;
    /// Store the library's `export` in its draft field
    /// (`os_dlsym(mod->module, name)`); whether it was found.
    fn load_export(&mut self, draft: Self::Draft, export: Export) -> bool;
    /// `mod->ver()`.
    fn call_ver(&mut self, draft: Self::Draft) -> u32;
    /// `LIBOBS_API_VER`.
    fn api_ver(&mut self) -> u32;
    /// `mod->bin_path = bstrdup(path)`, `mod->file` from it,
    /// `mod->mod_name = get_module_name(mod->file)` and
    /// `mod->data_path = bstrdup(data_path)`.
    fn set_paths(&mut self, draft: Self::Draft);
    /// `mod->next = obs->first_module`, `mod->load_state =
    /// OBS_MODULE_ENABLED` and `da_init` of the four registration lists.
    fn link(&mut self, draft: Self::Draft);
    /// `mod->file != NULL`.
    fn has_file(&mut self, draft: Self::Draft) -> bool;
    /// `obs_module_load_metadata(mod)`.
    fn load_metadata(&mut self, draft: Self::Draft);
    /// `*module = bmemdup(mod, sizeof(*mod))`.
    fn store(&mut self, draft: Self::Draft) -> Self::Module;
    /// `obs->first_module = module`.
    fn set_first(&mut self, module: Self::Module);
    /// `mod->set_pointer(module)`.
    fn set_pointer(&mut self, draft: Self::Draft, module: Self::Module);
    /// `mod->set_locale != NULL`.
    fn has_set_locale(&mut self, draft: Self::Draft) -> bool;
    /// `mod->set_locale(obs->locale)`.
    fn set_locale(&mut self, draft: Self::Draft);
}

/// `obs_open_module`.
pub fn open_module<E: ModuleOpenEnv>(_env: &mut E) -> i32 {
    todo!("#6365 GREEN")
}
