//! `obs_sceneitem_do_transition` over the private adapter
//! `libobs/obs-sceneitem-do-transition-fields.c.h`, which keeps the item's
//! fields, the running check and every libobs call in C. No layout is
//! mirrored.
use crate::item_do_transition::{self, Transition};
use core::ffi::c_void;
use core::ptr::NonNull;

unsafe extern "C" {
    fn obs_sceneitem_do_transition_slot(item: *mut c_void, show: bool) -> *mut c_void;
    fn obs_sceneitem_do_transition_release(transition: *mut c_void);
    fn obs_sceneitem_do_transition_running(transition: *mut c_void) -> bool;
    fn obs_sceneitem_do_transition_force_stop(transition: *mut c_void);
    fn obs_sceneitem_do_transition_clear(transition: *mut c_void);
    fn obs_sceneitem_do_transition_get(item: *mut c_void, visible: bool) -> *mut c_void;
    fn obs_sceneitem_do_transition_duration(item: *mut c_void, visible: bool) -> u32;
    fn obs_sceneitem_do_transition_source(item: *mut c_void) -> *mut c_void;
    fn obs_sceneitem_do_transition_width(source: *mut c_void) -> u32;
    fn obs_sceneitem_do_transition_height(source: *mut c_void) -> u32;
    fn obs_sceneitem_do_transition_set_size(transition: *mut c_void, cx: u32, cy: u32);
    fn obs_sceneitem_do_transition_center(transition: *mut c_void);
    fn obs_sceneitem_do_transition_scale_aspect(transition: *mut c_void);
    fn obs_sceneitem_do_transition_parent(item: *mut c_void) -> *mut c_void;
    fn obs_sceneitem_do_transition_add_child(parent: *mut c_void, transition: *mut c_void);
    fn obs_sceneitem_do_transition_handler(transition: *mut c_void) -> *mut c_void;
    fn obs_sceneitem_do_transition_connect(handler: *mut c_void, parent: *mut c_void);
    fn obs_sceneitem_do_transition_set(transition: *mut c_void, source: *mut c_void);
    fn obs_sceneitem_do_transition_start(transition: *mut c_void, duration: u32, dest: *mut c_void);
}

/// A source pointer as the original passes it on, NULL included.
#[derive(Clone, Copy)]
struct Source(*mut c_void);

/// A source's non-NULL signal handler.
struct Handler(NonNull<c_void>);

/// A live, non-NULL scene item.
struct Item(NonNull<c_void>);

impl Item {
    fn ptr(&self) -> *mut c_void {
        self.0.as_ptr()
    }
}

fn ptr(source: Option<Source>) -> *mut c_void {
    source.map_or(core::ptr::null_mut(), |source| source.0)
}

// SAFETY (every call below): the item is live for the call, as the caller
// of obs_sceneitem_do_transition() guarantees; sources and handlers are the
// pointers libobs just returned for it, passed on unchanged as the original
// does, and each libobs call takes NULL where the original may pass NULL.
impl Transition for Item {
    type Source = Source;
    type Handler = Handler;

    fn slot(&self, show: bool) -> Source {
        // SAFETY: see the impl.
        Source(unsafe { obs_sceneitem_do_transition_slot(self.ptr(), show) })
    }

    fn release(&self, transition: Source) {
        // SAFETY: see the impl; the reference slot() or transition() took,
        // or NULL.
        unsafe { obs_sceneitem_do_transition_release(transition.0) }
    }

    fn running(&self, transition: Source) -> bool {
        // SAFETY: see the impl; NULL gives false.
        unsafe { obs_sceneitem_do_transition_running(transition.0) }
    }

    fn force_stop(&self, transition: Source) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_do_transition_force_stop(transition.0) }
    }

    fn clear(&self, transition: Source) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_do_transition_clear(transition.0) }
    }

    fn transition(&self, visible: bool) -> Option<Source> {
        // SAFETY: see the impl.
        let transition = unsafe { obs_sceneitem_do_transition_get(self.ptr(), visible) };
        (!transition.is_null()).then_some(Source(transition))
    }

    fn duration(&self, visible: bool) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_do_transition_duration(self.ptr(), visible) }
    }

    fn source(&self) -> Source {
        // SAFETY: see the impl.
        Source(unsafe { obs_sceneitem_do_transition_source(self.ptr()) })
    }

    fn width(&self, source: Source) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_do_transition_width(source.0) }
    }

    fn height(&self, source: Source) -> u32 {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_do_transition_height(source.0) }
    }

    fn set_size(&self, transition: Source, cx: u32, cy: u32) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_do_transition_set_size(transition.0, cx, cy) }
    }

    fn center(&self, transition: Source) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_do_transition_center(transition.0) }
    }

    fn scale_aspect(&self, transition: Source) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_do_transition_scale_aspect(transition.0) }
    }

    fn parent(&self) -> Source {
        // SAFETY: see the impl.
        Source(unsafe { obs_sceneitem_do_transition_parent(self.ptr()) })
    }

    fn add_active_child(&self, parent: Source, child: Source) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_do_transition_add_child(parent.0, child.0) }
    }

    fn signal_handler(&self, source: Source) -> Option<Handler> {
        // SAFETY: see the impl.
        NonNull::new(unsafe { obs_sceneitem_do_transition_handler(source.0) }).map(Handler)
    }

    fn connect(&self, handler: Handler, parent: Source) {
        // SAFETY: see the impl; the handler is non-NULL.
        unsafe { obs_sceneitem_do_transition_connect(handler.0.as_ptr(), parent.0) }
    }

    fn set(&self, transition: Source, source: Option<Source>) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_do_transition_set(transition.0, ptr(source)) }
    }

    fn start(&self, transition: Source, duration_ms: u32, dest: Option<Source>) {
        // SAFETY: see the impl.
        unsafe { obs_sceneitem_do_transition_start(transition.0, duration_ms, ptr(dest)) }
    }
}

/// `obs_sceneitem_do_transition(item, visible)`: a NULL item does nothing.
/// `EXPORT` in `obs.h` (`rust-exports.d`).
///
/// # Safety
/// As the original: `item` is NULL or a live scene item.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_do_transition(item: *mut c_void, visible: bool) {
    if let Some(item) = NonNull::new(item) {
        item_do_transition::do_transition(&Item(item), visible);
    }
}
