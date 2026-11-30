//! The public source constructors of
//! `libobs/obs-source-public-constructors.c.h`: `obs_source_create()` and
//! `obs_source_create_private()` (`EXPORT`, `rust-exports.d`), and
//! `obs_source_create_canvas()`, `obs_source_create_private_with_canvas()`
//! and `obs_source_create_set_last_ver()` (declared in `obs-internal.h`
//! without `EXPORT`, hidden through `rust-hidden.d`). Their one call stays
//! behind the adapter of `obs-source-public-constructors-fields.c.h`.
use core::ffi::{c_char, c_void};
use core::ptr;

use crate::source_public_constructors::{self, CreateInternalArgs, SourcePublicConstructors};

unsafe extern "C" {
    fn obs_source_public_constructors_create_internal(
        id: *const c_char,
        name: *const c_char,
        uuid: *const c_char,
        settings: *mut c_void,
        hotkey_data: *mut c_void,
        private: bool,
        last_obs_ver: u32,
        canvas: *mut c_void,
    ) -> *mut c_void;
}

/// A C string or NULL, passed on unread.
#[derive(Clone, Copy)]
struct Str(*const c_char);

impl Default for Str {
    fn default() -> Self {
        Self(ptr::null())
    }
}

/// An `obs_data_t` or `obs_canvas_t` handle or NULL, passed on unread.
#[derive(Clone, Copy)]
struct Handle(*mut c_void);

impl Default for Handle {
    fn default() -> Self {
        Self(ptr::null_mut())
    }
}

/// The libobs creation behind the adapter.
struct Libobs;

impl SourcePublicConstructors for Libobs {
    type Str = Str;
    type Data = Handle;
    type Canvas = Handle;
    type Source = *mut c_void;

    fn create_internal(&mut self, args: CreateInternalArgs<Str, Handle, Handle>) -> *mut c_void {
        // SAFETY: every handle is the caller's, unchanged, or NULL, which
        // the creation accepts in each of these places; the caller's
        // contract (each export's `# Safety`) covers the rest.
        unsafe {
            obs_source_public_constructors_create_internal(
                args.id.0,
                args.name.0,
                args.uuid.0,
                args.settings.0,
                args.hotkey_data.0,
                args.private,
                args.last_obs_ver,
                args.canvas.0,
            )
        }
    }
}

/// `obs_source_t *obs_source_create(const char *id, const char *name,
/// obs_data_t *settings, obs_data_t *hotkey_data)`.
///
/// # Safety
/// As the original: libobs started, `id` and `name` C strings or NULL where
/// libobs takes them, `settings` and `hotkey_data` live data objects or
/// NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_create(
    id: *const c_char,
    name: *const c_char,
    settings: *mut c_void,
    hotkey_data: *mut c_void,
) -> *mut c_void {
    source_public_constructors::create(
        &mut Libobs,
        Str(id),
        Str(name),
        Handle(settings),
        Handle(hotkey_data),
    )
}

/// `obs_source_t *obs_source_create_private(const char *id, const char
/// *name, obs_data_t *settings)`.
///
/// # Safety
/// As [`obs_source_create`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_create_private(
    id: *const c_char,
    name: *const c_char,
    settings: *mut c_void,
) -> *mut c_void {
    source_public_constructors::create_private(&mut Libobs, Str(id), Str(name), Handle(settings))
}

/// `obs_source_t *obs_source_create_canvas(obs_canvas_t *canvas, const char
/// *id, const char *name, obs_data_t *settings, obs_data_t *hotkey_data)`.
///
/// # Safety
/// As [`obs_source_create`], with `canvas` a live canvas or NULL.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_create_canvas(
    canvas: *mut c_void,
    id: *const c_char,
    name: *const c_char,
    settings: *mut c_void,
    hotkey_data: *mut c_void,
) -> *mut c_void {
    source_public_constructors::create_canvas(
        &mut Libobs,
        Handle(canvas),
        Str(id),
        Str(name),
        Handle(settings),
        Handle(hotkey_data),
    )
}

/// `obs_source_t *obs_source_create_private_with_canvas(obs_canvas_t
/// *canvas, const char *id, const char *name, obs_data_t *settings)`.
///
/// # Safety
/// As [`obs_source_create_canvas`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_create_private_with_canvas(
    canvas: *mut c_void,
    id: *const c_char,
    name: *const c_char,
    settings: *mut c_void,
) -> *mut c_void {
    source_public_constructors::create_private_with_canvas(
        &mut Libobs,
        Handle(canvas),
        Str(id),
        Str(name),
        Handle(settings),
    )
}

/// `obs_source_t *obs_source_create_set_last_ver(obs_canvas_t *canvas, const
/// char *id, const char *name, const char *uuid, obs_data_t *settings,
/// obs_data_t *hotkey_data, uint32_t last_obs_ver, bool is_private)`.
///
/// # Safety
/// As [`obs_source_create_canvas`], with `uuid` a C string or NULL.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_source_create_set_last_ver(
    canvas: *mut c_void,
    id: *const c_char,
    name: *const c_char,
    uuid: *const c_char,
    settings: *mut c_void,
    hotkey_data: *mut c_void,
    last_obs_ver: u32,
    is_private: bool,
) -> *mut c_void {
    source_public_constructors::create_set_last_ver(
        &mut Libobs,
        Handle(canvas),
        Str(id),
        Str(name),
        Str(uuid),
        Handle(settings),
        Handle(hotkey_data),
        last_obs_ver,
        is_private,
    )
}
