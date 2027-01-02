//! The registries of sources and canvases for the fixtures of the source oracles
//! (`oracle/source_registry.h`): obs-c-oracle does not link obs-core, so a
//! parity test calls [`install`] before it runs a probe.
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::{self, NonNull};
use obs_core::context_registry::Place;
use obs_core::ffi::context_names::obs_context_name_hints_forget;
use obs_core::ffi::context_registry::{Held, Kind, obs_context_data};

type Context = *mut obs_context_data;
/// `&canvas->sources_registry`.
type Slot = *mut *mut c_void;

#[repr(C)]
struct Ops {
    insert: unsafe extern "C" fn(c_int, Context, *const c_char),
    remove: unsafe extern "C" fn(c_int, Context),
    contains: unsafe extern "C" fn(c_int, *const obs_context_data) -> bool,
    find: unsafe extern "C" fn(c_int, *const c_char) -> Context,
    walk: unsafe extern "C" fn(c_int, *mut u64) -> Context,
    canvas_insert: unsafe extern "C" fn(Slot, Context, *const c_char),
    canvas_remove: unsafe extern "C" fn(Slot, Context),
    canvas_first: unsafe extern "C" fn(Slot) -> Context,
}

unsafe extern "C" {
    fn oracle_source_registry_set_ops(ops: *const Ops);
}

/// `ORACLE_SOURCES` of `enum oracle_registry`.
const SOURCES: c_int = 0;
/// `ORACLE_NAMED_CANVASES`.
const NAMED_CANVASES: c_int = 3;

fn held(registry: c_int) -> Held {
    let kind = match registry {
        SOURCES => Kind::Source,
        1 => Kind::PublicSource,
        2 => Kind::Canvas,
        _ => Kind::NamedCanvas,
    };
    // SAFETY: a fixture's core is in use on this thread, or its mutex is held.
    unsafe { Held::new(kind) }
}

fn object<T>(context: *const T) -> NonNull<c_void> {
    NonNull::new(context.cast_mut().cast()).expect("a context")
}

fn bytes<'a>(text: *const c_char) -> &'a [u8] {
    if text.is_null() {
        return b"";
    }
    // SAFETY: the fixture's NUL-terminated key, which outlives the call.
    unsafe { CStr::from_ptr(text) }.to_bytes()
}

unsafe extern "C" fn insert(registry: c_int, context: Context, key: *const c_char) {
    held(registry).insert(object(context), bytes(key));
}

unsafe extern "C" fn remove(registry: c_int, context: Context) {
    let sources = held(registry);
    sources.remove(object(context));
    obs_context_name_hints_forget(sources.as_table());
}

unsafe extern "C" fn contains(registry: c_int, context: *const obs_context_data) -> bool {
    held(registry).contains(object(context))
}

unsafe extern "C" fn find(registry: c_int, key: *const c_char) -> Context {
    held(registry)
        .find(bytes(key))
        .map_or(ptr::null_mut(), |found| found.as_ptr().cast())
}

/// The oldest object at `*place` or after it, as `obs_source_registry_walk()`.
unsafe extern "C" fn walk(registry: c_int, place: *mut u64) -> Context {
    // SAFETY: the oracle's own variable.
    let place = unsafe { &mut *place };
    let Some((at, found)) = held(registry).at(Place::from_order(*place)) else {
        return ptr::null_mut();
    };
    *place = at.past().order();
    found.as_ptr().cast()
}

/// The registry of one canvas of a fixture.
fn canvas(registry: Slot) -> Held {
    // SAFETY: the fixture's canvas, which only this thread uses.
    unsafe { Held::of_canvas(NonNull::new(registry).expect("a registry")) }
}

unsafe extern "C" fn canvas_insert(registry: Slot, context: Context, key: *const c_char) {
    canvas(registry).insert(object(context), bytes(key));
}

unsafe extern "C" fn canvas_remove(registry: Slot, context: Context) {
    canvas(registry).remove(object(context));
}

unsafe extern "C" fn canvas_first(registry: Slot) -> Context {
    canvas(registry)
        .at(Place::default())
        .map_or(ptr::null_mut(), |(_, first)| first.as_ptr().cast())
}

static OPS: Ops = Ops {
    insert,
    remove,
    contains,
    find,
    walk,
    canvas_insert,
    canvas_remove,
    canvas_first,
};

/// Give the oracles the calls. They are the same each time.
pub fn install() {
    // SAFETY: the table is static.
    unsafe { oracle_source_registry_set_ops(&OPS) };
}

/// Every source of the fixture in use, for a mutant's walk: the oldest at
/// `place` or after it.
pub fn at(place: Place) -> Option<(Place, *mut c_void)> {
    held(SOURCES)
        .at(place)
        .map(|(place, source)| (place, source.as_ptr()))
}

/// [`at`] for the named canvases.
pub fn canvas_at(place: Place) -> Option<(Place, *mut c_void)> {
    held(NAMED_CANVASES)
        .at(place)
        .map(|(place, canvas)| (place, canvas.as_ptr()))
}

/// List a source as the newest one.
pub fn add(source: *mut c_void, uuid: &CStr) {
    held(SOURCES).insert(object(source), uuid.to_bytes());
}

/// Take a source out.
pub fn take(source: *mut c_void) {
    held(SOURCES).remove(object(source));
}

/// The source with this UUID.
pub fn by_uuid(uuid: *const c_char) -> *mut c_void {
    held(SOURCES)
        .find(bytes(uuid))
        .map_or(ptr::null_mut(), NonNull::as_ptr)
}

/// Give a source a new UUID in the registry.
pub fn list_uuid(source: *mut c_void, uuid: *const c_char) {
    held(SOURCES).rename(object(source), Some(bytes(uuid)));
}
