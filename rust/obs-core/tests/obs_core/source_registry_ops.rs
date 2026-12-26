//! The registries of sources for the fixtures of the source oracles
//! (`oracle/source_registry.h`): obs-c-oracle does not link obs-core, so a
//! parity test calls [`install`] before it runs a probe.
use core::ffi::{CStr, c_char, c_void};
use core::ptr::{self, NonNull};
use obs_core::context_registry::Place;
use obs_core::ffi::canvas_sources::CanvasSources;
use obs_core::ffi::context_names::obs_context_name_hints_forget;
use obs_core::ffi::context_registry::{Held, Kind, obs_context_data, obs_source_registry_walk};

type Context = *mut obs_context_data;

#[repr(C)]
struct Ops {
    insert: unsafe extern "C" fn(bool, Context, *const c_char),
    remove: unsafe extern "C" fn(bool, Context),
    contains: unsafe extern "C" fn(bool, *const obs_context_data) -> bool,
    find: unsafe extern "C" fn(bool, *const c_char) -> Context,
    walk: unsafe extern "C" fn(bool, *mut u64) -> Context,
    canvas_insert: unsafe extern "C" fn(*mut c_void, *mut c_void),
    canvas_remove: unsafe extern "C" fn(*mut c_void, *mut c_void),
    canvas_walk: unsafe extern "C" fn(*mut c_void, *mut u64) -> *mut c_void,
}

unsafe extern "C" {
    fn oracle_source_registry_set_ops(ops: *const Ops);
}

fn held(public_only: bool) -> Held {
    let kind = if public_only {
        Kind::PublicSource
    } else {
        Kind::Source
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

unsafe extern "C" fn insert(public_only: bool, context: Context, key: *const c_char) {
    held(public_only).insert(object(context), bytes(key));
}

unsafe extern "C" fn remove(public_only: bool, context: Context) {
    let sources = held(public_only);
    sources.remove(object(context));
    obs_context_name_hints_forget(sources.as_table());
}

unsafe extern "C" fn contains(public_only: bool, context: *const obs_context_data) -> bool {
    held(public_only).contains(object(context))
}

unsafe extern "C" fn find(public_only: bool, key: *const c_char) -> Context {
    held(public_only)
        .find(bytes(key))
        .map_or(ptr::null_mut(), |found| found.as_ptr().cast())
}

/// The locked list of a fixture's canvas.
fn canvas_list(canvas: *mut c_void) -> CanvasSources {
    // SAFETY: a fixture's canvas, which outlives the call.
    unsafe { CanvasSources::lock(object(canvas)) }
}

pub unsafe extern "C" fn canvas_insert(canvas: *mut c_void, source: *mut c_void) {
    // SAFETY: a fixture's source that is in no list.
    let duplicate = unsafe { canvas_list(canvas).insert(object(source)) };
    assert!(duplicate.is_none(), "the fixture's names are unique");
}

unsafe extern "C" fn canvas_remove(canvas: *mut c_void, source: *mut c_void) {
    // SAFETY: a fixture's source.
    assert!(unsafe { canvas_list(canvas).remove(object(source)) });
}

/// The source at `*place` or after it, with `*place` moved past it.
unsafe extern "C" fn canvas_walk(canvas: *mut c_void, place: *mut u64) -> *mut c_void {
    // SAFETY: the caller's own place.
    let place = unsafe { &mut *place };
    let Some((at, source)) = canvas_list(canvas).at(Place::from_order(*place)) else {
        return ptr::null_mut();
    };
    *place = at.past().order();
    source.as_ptr()
}

/// The sources in the list of a fixture's canvas, the oldest first.
pub fn canvas_sources(canvas: *mut c_void) -> Vec<*mut c_void> {
    let mut place = 0;
    core::iter::from_fn(|| {
        // SAFETY: the place is this call's own.
        let source = unsafe { canvas_walk(canvas, &mut place) };
        (!source.is_null()).then_some(source)
    })
    .collect()
}

static OPS: Ops = Ops {
    insert,
    remove,
    contains,
    find,
    walk: obs_source_registry_walk,
    canvas_insert,
    canvas_remove,
    canvas_walk,
};

/// Give the oracles the calls. They are the same each time.
pub fn install() {
    // SAFETY: the table is static.
    unsafe { oracle_source_registry_set_ops(&OPS) };
}

/// Every source of the fixture in use, for a mutant's walk: the oldest at
/// `place` or after it.
pub fn at(place: Place) -> Option<(Place, *mut c_void)> {
    held(false)
        .at(place)
        .map(|(place, source)| (place, source.as_ptr()))
}

/// List a source as the newest one.
pub fn add(source: *mut c_void, uuid: &CStr) {
    held(false).insert(object(source), uuid.to_bytes());
}

/// Take a source out.
pub fn take(source: *mut c_void) {
    held(false).remove(object(source));
}

/// The source with this UUID.
pub fn by_uuid(uuid: *const c_char) -> *mut c_void {
    held(false)
        .find(bytes(uuid))
        .map_or(ptr::null_mut(), NonNull::as_ptr)
}

/// Give a source a new UUID in the registry.
pub fn list_uuid(source: *mut c_void, uuid: *const c_char) {
    held(false).rename(object(source), Some(bytes(uuid)));
}
