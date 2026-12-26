//! `obs_get_source_by_uuid()`, `obs_get_canvas_by_uuid()`,
//! `obs_get_source_by_name()`, `obs_get_canvas_by_name()`,
//! `obs_canvas_get_source_by_name()` and `obs_get_transition_by_name()` over
//! C-owned state: each table's mutex, head, uthash lookup, per-context fields
//! and reference helpers behind the private adapters of
//! `libobs/obs-context-lookup-fields.c.h`. The UUID length rule, the lock
//! order, the name walk and the reference taken on a hit are the safe core's
//! ([`crate::context_lookup`]).
use crate::context_lookup::UUID_STR_LENGTH;
use crate::context_registry::Place;
use crate::ffi::canvas_sources;
use crate::ffi::context_registry::{self, Held};
use core::ffi::{CStr, c_char, c_void};
use core::ptr::{self, NonNull};

/// `struct obs_context_data *`: the first member of a source and of a canvas,
/// so a context handle, a `struct obs_source *` and an `obs_canvas_t *` are
/// the same address. Opaque here.
pub type Context = c_void;

/// The adapters' kind argument (`libobs/obs-context-lookup-fields.c.h`).
const SOURCES: u32 = 0;
const CANVASES: u32 = 1;
const PUBLIC_SOURCES: u32 = 2;
const MAIN_CANVAS_SOURCES: u32 = 3;
const NAMED_CANVASES: u32 = 4;
const CANVAS_SOURCES: u32 = 5;

unsafe extern "C" {
    fn obs_context_lookup_lock(kind: u32, canvas: *mut Context);
    fn obs_context_lookup_unlock(kind: u32, canvas: *mut Context);
    fn obs_context_lookup_find_uuid(kind: u32, uuid: *const c_char) -> *mut Context;
    fn obs_context_lookup_first(kind: u32) -> *mut Context;
    fn obs_context_lookup_main_canvas() -> *mut Context;
    fn obs_context_lookup_has_hash_table(first: *const Context) -> bool;
    fn obs_context_lookup_hash_find(first: *mut Context, name: *const c_char) -> *mut Context;
    fn obs_context_lookup_is_private(context: *const Context) -> bool;
    fn obs_context_lookup_name(context: *const Context) -> *const c_char;
    fn obs_context_lookup_next(context: *const Context) -> *mut Context;
    fn obs_context_lookup_is_transition(source: *const Context) -> bool;
    fn obs_context_lookup_addref_safe(kind: u32, context: *mut Context) -> *mut Context;
    fn obs_context_lookup_source_addref_safe(source: *mut Context) -> *mut Context;
}

/// One table of the core: its kind and, for a canvas's own source list, the
/// canvas the caller lent. The other kinds ignore `canvas`.
struct Kind {
    kind: u32,
    canvas: *mut Context,
}

impl Kind {
    /// A table reached through the core's own fields.
    fn new(kind: u32) -> Self {
        Self {
            kind,
            canvas: ptr::null_mut(),
        }
    }

    /// The sources of `canvas` and their mutex.
    fn on(canvas: *mut Context) -> Self {
        Self {
            kind: CANVAS_SOURCES,
            canvas,
        }
    }

    /// The registry that replaced this table (#7702).
    ///
    /// # Safety
    /// This thread holds the table's mutex while it uses the result.
    unsafe fn registry(&self) -> Option<Held> {
        let kind = match self.kind {
            SOURCES => context_registry::Kind::Source,
            PUBLIC_SOURCES => context_registry::Kind::PublicSource,
            MAIN_CANVAS_SOURCES | CANVAS_SOURCES => {
                // SAFETY: by contract: the main canvas's mutex is locked, so
                // there is one, or the caller's canvas is live.
                return unsafe {
                    let canvas = if self.kind == CANVAS_SOURCES {
                        self.canvas
                    } else {
                        obs_context_lookup_main_canvas()
                    };
                    NonNull::new(canvas).map(|canvas| canvas_sources::held(canvas))
                };
            }
            _ => return None,
        };
        // SAFETY: the caller of the shim passes an initialized core.
        Some(unsafe { Held::new(kind) })
    }

    fn name(&self, context: NonNull<Context>) -> Option<&CStr> {
        // SAFETY: `context` is a listed context under this table's mutex.
        let ptr = unsafe { obs_context_lookup_name(context.as_ptr()) };
        if ptr.is_null() {
            None
        } else {
            // SAFETY: `context->name` is a NUL-terminated C string owned by
            // the context and kept alive while the table's mutex is held.
            Some(unsafe { CStr::from_ptr(ptr) })
        }
    }
}

impl crate::context_lookup::UuidTable for Kind {
    type Context = NonNull<Context>;

    fn lock(&mut self) {
        // SAFETY: locks the initialized core's mutex for this table.
        unsafe { obs_context_lookup_lock(self.kind, self.canvas) }
    }

    fn unlock(&mut self) {
        // SAFETY: paired with this lookup's own `lock`.
        unsafe { obs_context_lookup_unlock(self.kind, self.canvas) }
    }

    fn find_uuid(&mut self, uuid: &[u8; UUID_STR_LENGTH]) -> Option<NonNull<Context>> {
        // SAFETY: called under this table's mutex.
        if let Some(sources) = unsafe { self.registry() } {
            return sources.find(uuid);
        }
        // SAFETY: `uuid` is a table key of exactly `UUID_STR_LENGTH` bytes, so
        // the hash lookup compares the bytes it hashes; the table is under
        // this table's mutex.
        NonNull::new(unsafe {
            obs_context_lookup_find_uuid(self.kind, uuid.as_ptr().cast::<c_char>())
        })
    }

    fn addref_safe(&mut self, context: NonNull<Context>) -> Option<NonNull<Context>> {
        // SAFETY: `context` is a matched context of this table under its
        // mutex; the adapter answers it or NULL for one being destroyed.
        NonNull::new(unsafe { obs_context_lookup_addref_safe(self.kind, context.as_ptr()) })
    }
}

impl crate::registry_by_name::NameRegistry for Kind {
    type Entry = NonNull<Context>;

    fn lock(&mut self) {
        // SAFETY: locks the initialized core's mutex for this table.
        unsafe { obs_context_lookup_lock(self.kind, self.canvas) }
    }

    fn unlock(&mut self) {
        // SAFETY: paired with this lookup's own `lock`.
        unsafe { obs_context_lookup_unlock(self.kind, self.canvas) }
    }

    fn first(&mut self) -> Option<NonNull<Context>> {
        // SAFETY: read under this table's mutex, which `lock` holds.
        match unsafe { self.registry() } {
            Some(sources) => sources.at(Place::default()).map(|(_, first)| first),
            // SAFETY: as above.
            None => NonNull::new(unsafe { obs_context_lookup_first(self.kind) }),
        }
    }

    fn has_hash_table(&mut self, first: NonNull<Context>) -> bool {
        // SAFETY: `first` is the live list head under this table's mutex.
        unsafe { self.registry().is_some() || obs_context_lookup_has_hash_table(first.as_ptr()) }
    }

    fn hash_find(&mut self, first: NonNull<Context>, name: &CStr) -> Option<NonNull<Context>> {
        // SAFETY: called under this table's mutex.
        if let Some(sources) = unsafe { self.registry() } {
            return sources.find(name.to_bytes());
        }
        // SAFETY: `first` carries a uthash table under this table's mutex and
        // `name` is a valid NUL-terminated C string.
        NonNull::new(unsafe { obs_context_lookup_hash_find(first.as_ptr(), name.as_ptr()) })
    }

    fn is_private(&mut self, entry: NonNull<Context>) -> bool {
        // SAFETY: `entry` is a listed context under this table's mutex.
        unsafe { obs_context_lookup_is_private(entry.as_ptr()) }
    }

    fn entry_name(&mut self, entry: NonNull<Context>) -> Option<&CStr> {
        self.name(entry)
    }

    fn next(&mut self, entry: NonNull<Context>) -> Option<NonNull<Context>> {
        // SAFETY: `entry` is a listed context under this table's mutex.
        NonNull::new(unsafe { obs_context_lookup_next(entry.as_ptr()) })
    }

    fn addref_safe(&mut self, entry: NonNull<Context>) -> Option<NonNull<Context>> {
        // SAFETY: `entry` is a matched context of this table under its mutex;
        // the adapter answers it or NULL for one being destroyed.
        NonNull::new(unsafe { obs_context_lookup_addref_safe(self.kind, entry.as_ptr()) })
    }
}

impl crate::context_lookup::TransitionList for Kind {
    /// A source and its place among all sources.
    type Source = (Place, NonNull<Context>);

    fn lock(&mut self) {
        // SAFETY: locks the initialized core's sources mutex.
        unsafe { obs_context_lookup_lock(self.kind, self.canvas) }
    }

    fn unlock(&mut self) {
        // SAFETY: paired with this lookup's own `lock`.
        unsafe { obs_context_lookup_unlock(self.kind, self.canvas) }
    }

    fn first(&mut self) -> Option<Self::Source> {
        // SAFETY: read under the sources mutex, which `lock` holds.
        unsafe { self.registry() }?.at(Place::default())
    }

    fn is_transition(&mut self, (_, source): Self::Source) -> bool {
        // SAFETY: `source` is a listed source under the sources mutex.
        unsafe { obs_context_lookup_is_transition(source.as_ptr()) }
    }

    fn source_name(&mut self, (_, source): Self::Source) -> Option<&CStr> {
        self.name(source)
    }

    fn next(&mut self, (place, _): Self::Source) -> Option<Self::Source> {
        // SAFETY: read under the sources mutex.
        unsafe { self.registry() }?.at(place.past())
    }

    fn addref_safe(&mut self, (place, source): Self::Source) -> Option<Self::Source> {
        // SAFETY: `source` is a matched source under the sources mutex. NULL
        // from the helper is a source whose last reference is going away.
        NonNull::new(unsafe { obs_context_lookup_source_addref_safe(source.as_ptr()) })
            .map(|source| (place, source))
    }
}

/// The C string behind `text`, or `None` for NULL.
///
/// # Safety
/// `text` is either NULL or a valid NUL-terminated C string that outlives the
/// borrowed `'a`.
unsafe fn text<'a>(text: *const c_char) -> Option<&'a CStr> {
    if text.is_null() {
        None
    } else {
        // SAFETY: the caller contract of each shim guarantees a valid
        // NUL-terminated C string when the pointer is non-NULL, and the string
        // outlives the lookup.
        Some(unsafe { CStr::from_ptr(text) })
    }
}

/// One UUID table lookup, with the table's kind.
unsafe fn by_uuid(kind: u32, uuid: *const c_char) -> *mut Context {
    // SAFETY: forwards the caller contract to `text`.
    let uuid = unsafe { text(uuid) };
    crate::context_lookup::context_by_uuid(&mut Kind::new(kind), uuid)
        .map_or(ptr::null_mut(), NonNull::as_ptr)
}

/// Returns a new strong reference to the source with `uuid`, or NULL if none
/// matches.
///
/// # Safety
/// As for the C function: the core is initialized, and `uuid` is either NULL
/// or a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_get_source_by_uuid(uuid: *const c_char) -> *mut Context {
    // SAFETY: forwards the caller contract to `by_uuid`.
    unsafe { by_uuid(SOURCES, uuid) }
}

/// Returns a new strong reference to the canvas with `uuid`, or NULL if none
/// matches.
///
/// # Safety
/// As for [`obs_get_source_by_uuid`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_get_canvas_by_uuid(uuid: *const c_char) -> *mut Context {
    // SAFETY: forwards the caller contract to `by_uuid`.
    unsafe { by_uuid(CANVASES, uuid) }
}

/// Returns a new strong reference to the source called `name`, or NULL if none
/// matches.
///
/// # Safety
/// As for the C function: the core is initialized, and `name` is either NULL
/// or a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_get_source_by_name(name: *const c_char) -> *mut Context {
    // SAFETY: forwards the caller contract to `text`.
    let name = unsafe { text(name) };
    crate::context_lookup::source_by_name(
        &mut Kind::new(PUBLIC_SOURCES),
        &mut Kind::new(MAIN_CANVAS_SOURCES),
        name,
    )
    .map_or(ptr::null_mut(), NonNull::as_ptr)
}

/// Returns a new strong reference to the canvas called `name`, or NULL if none
/// matches.
///
/// # Safety
/// As for [`obs_get_source_by_name`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_get_canvas_by_name(name: *const c_char) -> *mut Context {
    // SAFETY: forwards the caller contract to `text`.
    let name = unsafe { text(name) };
    crate::context_lookup::canvas_by_name(&mut Kind::new(NAMED_CANVASES), name)
        .map_or(ptr::null_mut(), NonNull::as_ptr)
}

/// Returns a new strong reference to the source called `name` on `canvas`, or
/// NULL if none matches.
///
/// # Safety
/// As for the C function: the core is initialized, `canvas` is a live canvas
/// and `name` is either NULL or a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_get_source_by_name(
    canvas: *mut Context,
    name: *const c_char,
) -> *mut Context {
    if canvas.is_null() {
        // The C takes the address of a NULL canvas's mutex; refusing here is
        // the NULL an empty list would have returned.
        return ptr::null_mut();
    }

    // SAFETY: forwards the caller contract to `text`.
    let name = unsafe { text(name) };
    crate::context_lookup::canvas_source_by_name(&mut Kind::on(canvas), name)
        .map_or(ptr::null_mut(), NonNull::as_ptr)
}

/// Returns a new strong reference to the transition called `name`, or NULL if
/// none matches or the match is being destroyed.
///
/// # Safety
/// As for [`obs_get_source_by_name`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_get_transition_by_name(name: *const c_char) -> *mut Context {
    // SAFETY: forwards the caller contract to `text`.
    let name = unsafe { text(name) };
    crate::context_lookup::transition_by_name(&mut Kind::new(SOURCES), name)
        .map_or(ptr::null_mut(), |(_, source)| source.as_ptr())
}
