//! C ABI for `libobs/obs-module-open.c.h` (#6365).
//!
//! `obs_open_module` is public (`obs.h`). The private `struct obs_module`
//! layout (a zeroed draft on the adapter's stack), `obs` and its module list
//! head and locale, `obs_host_skip_module`, `os_dlopen`/`os_dlsym` into the
//! module's typed callbacks, the module's own callbacks, `LIBOBS_API_VER` and
//! the `bmalloc` storage stay behind the thin C adapters in
//! `libobs/obs-module-open-fields.c.h`; Rust mirrors no C struct layout and
//! logs through `blog()` itself.

use core::ffi::{c_char, c_int, c_void};
use core::marker::PhantomData;
use core::ptr::NonNull;

use crate::module_open::{self, Export, Log, ModuleOpenEnv};

/// Opaque `struct obs_module`.
#[repr(C)]
#[allow(non_camel_case_types)]
pub struct obs_module {
    _private: [u8; 0],
}

/// `LOG_WARNING` and `LOG_DEBUG` in `util/base.h`.
const LOG_WARNING: c_int = 200;
const LOG_DEBUG: c_int = 400;

type DraftBody = unsafe extern "C" fn(draft: *mut obs_module, ctx: *mut c_void);

unsafe extern "C" {
    fn obs_module_open_core_live() -> bool;
    fn obs_module_open_skip(path: *const c_char) -> bool;
    fn obs_module_open_with_draft(body: DraftBody, ctx: *mut c_void);
    fn obs_module_open_library(module: *mut obs_module, path: *const c_char) -> bool;
    fn obs_module_open_export(module: *mut obs_module, which: c_int) -> bool;
    fn obs_module_open_call_ver(module: *mut obs_module) -> u32;
    fn obs_module_open_api_ver() -> u32;
    fn obs_module_open_set_paths(
        module: *mut obs_module,
        path: *const c_char,
        data_path: *const c_char,
    );
    fn obs_module_open_link(module: *mut obs_module);
    fn obs_module_open_file(module: *const obs_module) -> *const c_char;
    fn obs_module_open_load_metadata(module: *mut obs_module);
    fn obs_module_open_store(
        module: *const obs_module,
        out: *mut *mut obs_module,
    ) -> *mut obs_module;
    fn obs_module_open_set_first(module: *mut obs_module);
    fn obs_module_open_set_pointer(draft: *mut obs_module, module: *mut obs_module);
    fn obs_module_open_has_set_locale(module: *const obs_module) -> bool;
    fn obs_module_open_set_locale(module: *mut obs_module);
    fn blog(level: c_int, format: *const c_char, ...);
}

/// `blog()`'s type.
pub type Blog = unsafe extern "C" fn(level: c_int, format: *const c_char, ...);

/// The logger `obs_open_module` writes through, replaceable by the oracle's
/// recording one in Tier 3.
pub trait Calls {
    fn blog() -> Blog;
}

/// libobs's own `blog()`.
pub enum Libobs {}

impl Calls for Libobs {
    fn blog() -> Blog {
        blog
    }
}

struct Core<C> {
    out: *mut *mut obs_module,
    path: *const c_char,
    data_path: *const c_char,
    calls: PhantomData<C>,
}

// SAFETY (every adapter call): the caller's output slot, path and data path
// are live for the call as the C reads them, `draft` is the adapter's live
// zeroed stack module for the duration of `with_draft`, and the core is live
// once `core_live` has said so (it is only asked after).
impl<C: Calls> ModuleOpenEnv for Core<C> {
    type Draft = NonNull<obs_module>;
    type Module = *mut obs_module;

    fn has_output(&mut self) -> bool {
        !self.out.is_null()
    }
    fn has_path(&mut self) -> bool {
        !self.path.is_null()
    }
    fn core_live(&mut self) -> bool {
        unsafe { obs_module_open_core_live() }
    }
    fn skip(&mut self) -> bool {
        unsafe { obs_module_open_skip(self.path) }
    }
    fn with_draft(&mut self, body: &mut dyn FnMut(&mut Self, Self::Draft)) {
        struct State<'a, C> {
            env: &'a mut Core<C>,
            body: &'a mut dyn FnMut(&mut Core<C>, NonNull<obs_module>),
        }

        unsafe extern "C" fn trampoline<C: Calls>(draft: *mut obs_module, ctx: *mut c_void) {
            // SAFETY: `ctx` is the `State` `with_draft` passes for this one
            // synchronous call, and `draft` the adapter's live stack module.
            let state = unsafe { &mut *ctx.cast::<State<'_, C>>() };
            if let Some(draft) = NonNull::new(draft) {
                (state.body)(state.env, draft);
            }
        }

        let mut state = State { env: self, body };
        unsafe { obs_module_open_with_draft(trampoline::<C>, (&raw mut state).cast()) }
    }
    fn log(&mut self, draft: Self::Draft, line: Log) {
        let blog = C::blog();
        // SAFETY: static formats, each given the arguments its conversions
        // name: the caller's path, a static export name, the draft's file
        // (non-NULL when logged) and two ints.
        unsafe {
            match line {
                Log::Separator => blog(LOG_DEBUG, c"---------------------------------".as_ptr()),
                Log::NotLoaded => blog(LOG_WARNING, c"Module '%s' not loaded".as_ptr(), self.path),
                Log::MissingExport(export) => blog(
                    LOG_DEBUG,
                    c"Required module function '%s' in module '%s' not found, loading of module failed"
                        .as_ptr(),
                    export.symbol().as_ptr(),
                    self.path,
                ),
                Log::Newer(ver) => blog(
                    LOG_WARNING,
                    c"Module '%s' compiled with newer libobs %d.%d".as_ptr(),
                    self.path,
                    ((ver >> 24) & 0xFF) as c_int,
                    ((ver >> 16) & 0xFF) as c_int,
                ),
                Log::Loading => blog(
                    LOG_DEBUG,
                    c"Loading module: %s".as_ptr(),
                    obs_module_open_file(draft.as_ptr()),
                ),
            }
        }
    }
    fn open(&mut self, draft: Self::Draft) -> bool {
        unsafe { obs_module_open_library(draft.as_ptr(), self.path) }
    }
    fn load_export(&mut self, draft: Self::Draft, export: Export) -> bool {
        unsafe { obs_module_open_export(draft.as_ptr(), export as c_int) }
    }
    fn call_ver(&mut self, draft: Self::Draft) -> u32 {
        unsafe { obs_module_open_call_ver(draft.as_ptr()) }
    }
    fn api_ver(&mut self) -> u32 {
        unsafe { obs_module_open_api_ver() }
    }
    fn set_paths(&mut self, draft: Self::Draft) {
        unsafe { obs_module_open_set_paths(draft.as_ptr(), self.path, self.data_path) }
    }
    fn link(&mut self, draft: Self::Draft) {
        unsafe { obs_module_open_link(draft.as_ptr()) }
    }
    fn has_file(&mut self, draft: Self::Draft) -> bool {
        !unsafe { obs_module_open_file(draft.as_ptr()) }.is_null()
    }
    fn load_metadata(&mut self, draft: Self::Draft) {
        unsafe { obs_module_open_load_metadata(draft.as_ptr()) }
    }
    fn store(&mut self, draft: Self::Draft) -> Self::Module {
        unsafe { obs_module_open_store(draft.as_ptr(), self.out) }
    }
    fn set_first(&mut self, module: Self::Module) {
        unsafe { obs_module_open_set_first(module) }
    }
    fn set_pointer(&mut self, draft: Self::Draft, module: Self::Module) {
        unsafe { obs_module_open_set_pointer(draft.as_ptr(), module) }
    }
    fn has_set_locale(&mut self, draft: Self::Draft) -> bool {
        unsafe { obs_module_open_has_set_locale(draft.as_ptr()) }
    }
    fn set_locale(&mut self, draft: Self::Draft) {
        unsafe { obs_module_open_set_locale(draft.as_ptr()) }
    }
}

/// Same contract as C `obs_open_module`, logging through `C::blog()`.
///
/// # Safety
/// As [`obs_open_module`].
pub unsafe fn open_module_with<C: Calls>(
    module: *mut *mut c_void,
    path: *const c_char,
    data_path: *const c_char,
) -> c_int {
    module_open::open_module(&mut Core::<C> {
        out: module.cast(),
        path,
        data_path,
        calls: PhantomData,
    })
}

/// Same contract as C `obs_open_module`.
///
/// # Safety
/// `module` is NULL or a writable `obs_module_t **`; `path` and `data_path`
/// are NULL or NUL-terminated; a library that opens and exports
/// `obs_module_set_pointer`, `obs_module_ver` and its optional callbacks
/// with the `obs-module.h` signatures.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_open_module(
    module: *mut *mut c_void,
    path: *const c_char,
    data_path: *const c_char,
) -> c_int {
    // SAFETY: forwarded from the C ABI caller.
    unsafe { open_module_with::<Libobs>(module, path, data_path) }
}
