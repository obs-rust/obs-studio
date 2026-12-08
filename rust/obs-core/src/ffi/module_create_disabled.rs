//! C ABI shim for `obs_create_disabled_module` (`libobs/obs-module-create-disabled.c.h`,
//! #5642).
//!
//! All private `struct obs_module` and `struct obs_core` field accesses and
//! allocator/helper calls stay behind thin C adapters in
//! `libobs/obs-module-create-disabled-fields.c.h`; Rust mirrors no C struct
//! layout and delegates ordering to `crate::module_create_disabled`.

use core::ffi::{c_char, c_int, c_void};

use crate::module_create_disabled::{DisabledModuleEnv, create_disabled_module};

unsafe extern "C" {
    fn obs_module_create_disabled_with_draft(
        body: unsafe extern "C" fn(draft: *mut c_void, ctx: *mut c_void),
        ctx: *mut c_void,
    );
    fn obs_module_create_disabled_strdup(str: *const c_char) -> *mut c_char;
    fn obs_module_create_disabled_set_bin_path(draft: *mut c_void, bin_path: *mut c_char);
    fn obs_module_create_disabled_file_name(bin_path: *const c_char) -> *const c_char;
    fn obs_module_create_disabled_set_file(draft: *mut c_void, file: *const c_char);
    fn obs_module_create_disabled_module_name(file: *const c_char) -> *mut c_char;
    fn obs_module_create_disabled_set_mod_name(draft: *mut c_void, mod_name: *mut c_char);
    fn obs_module_create_disabled_set_data_path(draft: *mut c_void, data_path: *mut c_char);
    fn obs_module_create_disabled_first() -> *mut c_void;
    fn obs_module_create_disabled_set_next(draft: *mut c_void, next: *mut c_void);
    fn obs_module_create_disabled_set_load_state(draft: *mut c_void, state: c_int);
    fn obs_module_create_disabled_init_sources(draft: *mut c_void);
    fn obs_module_create_disabled_init_outputs(draft: *mut c_void);
    fn obs_module_create_disabled_init_encoders(draft: *mut c_void);
    fn obs_module_create_disabled_init_services(draft: *mut c_void);
    fn obs_module_create_disabled_load_metadata(draft: *mut c_void);
    fn obs_module_create_disabled_clone(draft: *const c_void) -> *mut c_void;
    fn obs_module_create_disabled_set_first(module: *mut c_void);
}

struct DisabledModuleBridge;

impl DisabledModuleEnv for DisabledModuleBridge {
    type Draft = *mut c_void;
    type Module = *mut c_void;
    type OutSlot = *mut *mut c_void;
    type Path = *const c_char;
    type OwnedStr = *mut c_char;
    type FileName = *const c_char;
    type LoadState = c_int;

    fn with_zeroed_draft<F>(&mut self, body: F)
    where
        F: FnOnce(&mut Self, Self::Draft),
    {
        struct State<'a, F> {
            env: &'a mut DisabledModuleBridge,
            body: Option<F>,
        }

        unsafe extern "C" fn trampoline<F>(draft: *mut c_void, ctx: *mut c_void)
        where
            F: FnOnce(&mut DisabledModuleBridge, *mut c_void),
        {
            // SAFETY: `ctx` is `&mut State<F>` passed synchronously by
            // `with_zeroed_draft` and `draft` is the live zero-initialized
            // stack `struct obs_module *`.
            let state = unsafe { &mut *ctx.cast::<State<'_, F>>() };
            if let Some(body) = state.body.take() {
                body(state.env, draft);
            }
        }

        let mut state = State {
            env: self,
            body: Some(body),
        };
        // SAFETY: `trampoline::<F>` runs synchronously once with a live zeroed
        // stack `struct obs_module`.
        unsafe {
            obs_module_create_disabled_with_draft(trampoline::<F>, (&raw mut state).cast());
        }
    }

    fn dup_string(&mut self, value: Self::Path) -> Self::OwnedStr {
        // SAFETY: `bstrdup` returns NULL for NULL or duplicates a valid C string.
        unsafe { obs_module_create_disabled_strdup(value) }
    }

    fn set_bin_path(&mut self, draft: Self::Draft, bin_path: Self::OwnedStr) {
        // SAFETY: `draft` is the live stack `struct obs_module *`.
        unsafe {
            obs_module_create_disabled_set_bin_path(draft, bin_path);
        }
    }

    fn file_name(&mut self, bin_path: Self::OwnedStr) -> Self::FileName {
        // SAFETY: `bin_path` is NULL or the `bstrdup`-owned NUL-terminated path.
        unsafe { obs_module_create_disabled_file_name(bin_path.cast_const()) }
    }

    fn set_file(&mut self, draft: Self::Draft, file: Self::FileName) {
        // SAFETY: `draft` is the live stack `struct obs_module *`.
        unsafe {
            obs_module_create_disabled_set_file(draft, file);
        }
    }

    fn module_name(&mut self, file: Self::FileName) -> Self::OwnedStr {
        // SAFETY: `file` is NULL or a pointer into `bin_path`.
        unsafe { obs_module_create_disabled_module_name(file) }
    }

    fn set_mod_name(&mut self, draft: Self::Draft, mod_name: Self::OwnedStr) {
        // SAFETY: `draft` is the live stack `struct obs_module *`.
        unsafe {
            obs_module_create_disabled_set_mod_name(draft, mod_name);
        }
    }

    fn set_data_path(&mut self, draft: Self::Draft, data_path: Self::OwnedStr) {
        // SAFETY: `draft` is the live stack `struct obs_module *`.
        unsafe {
            obs_module_create_disabled_set_data_path(draft, data_path);
        }
    }

    fn first_disabled_module(&mut self) -> Self::Module {
        // SAFETY: libobs core `obs` is initialized per the C contract.
        unsafe { obs_module_create_disabled_first() }
    }

    fn set_next(&mut self, draft: Self::Draft, next: Self::Module) {
        // SAFETY: `draft` is the live stack `struct obs_module *`.
        unsafe {
            obs_module_create_disabled_set_next(draft, next);
        }
    }

    fn set_load_state(&mut self, draft: Self::Draft, state: Self::LoadState) {
        // SAFETY: `draft` is the live stack `struct obs_module *`.
        unsafe {
            obs_module_create_disabled_set_load_state(draft, state);
        }
    }

    fn init_sources(&mut self, draft: Self::Draft) {
        // SAFETY: `draft` is the live stack `struct obs_module *`.
        unsafe {
            obs_module_create_disabled_init_sources(draft);
        }
    }

    fn init_outputs(&mut self, draft: Self::Draft) {
        // SAFETY: `draft` is the live stack `struct obs_module *`.
        unsafe {
            obs_module_create_disabled_init_outputs(draft);
        }
    }

    fn init_encoders(&mut self, draft: Self::Draft) {
        // SAFETY: `draft` is the live stack `struct obs_module *`.
        unsafe {
            obs_module_create_disabled_init_encoders(draft);
        }
    }

    fn init_services(&mut self, draft: Self::Draft) {
        // SAFETY: `draft` is the live stack `struct obs_module *`.
        unsafe {
            obs_module_create_disabled_init_services(draft);
        }
    }

    fn load_metadata(&mut self, draft: Self::Draft) {
        // SAFETY: `draft` is the live stack `struct obs_module *` with
        // `data_path` and registries already initialized.
        unsafe {
            obs_module_create_disabled_load_metadata(draft);
        }
    }

    fn clone_draft(&mut self, draft: Self::Draft) -> Self::Module {
        // SAFETY: `draft` is the live stack `struct obs_module *`; returns a
        // `bmemdup`-allocated heap module compatible with `free_module`.
        unsafe { obs_module_create_disabled_clone(draft.cast_const()) }
    }

    fn store_output(&mut self, out: Self::OutSlot, module: Self::Module) {
        // SAFETY: `out` is a writable `obs_module_t **` per the C contract.
        unsafe {
            *out = module;
        }
    }

    fn set_first_disabled_module(&mut self, module: Self::Module) {
        // SAFETY: libobs core `obs` is initialized per the C contract.
        unsafe {
            obs_module_create_disabled_set_first(module);
        }
    }
}

/// Bridge for `obs_create_disabled_module`, usable directly by Tier 3 parity tests.
///
/// # Safety
/// Same contract as C `obs_create_disabled_module`: `module` must be a writable
/// `obs_module_t **`, `path` and `data_path` must be NULL or valid
/// NUL-terminated C strings, and libobs must be initialized.
pub unsafe fn create_disabled_module_bridge(
    module: *mut *mut c_void,
    path: *const c_char,
    data_path: *const c_char,
    state: c_int,
) -> bool {
    create_disabled_module(&mut DisabledModuleBridge, module, path, data_path, state)
}

/// # Safety
/// Same contract as C `obs_create_disabled_module`: `module` must be a writable
/// `obs_module_t **`, `path` and `data_path` must be NULL or valid
/// NUL-terminated C strings, and libobs must be initialized.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_create_disabled_module(
    module: *mut *mut c_void,
    path: *const c_char,
    data_path: *const c_char,
    state: c_int,
) -> bool {
    // SAFETY: forwarded from the C ABI caller.
    unsafe { create_disabled_module_bridge(module, path, data_path, state) }
}
