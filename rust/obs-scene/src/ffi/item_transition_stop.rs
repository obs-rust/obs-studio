//! The `"transition_stop"` handler of an item's show or hide transition over
//! the private adapter `libobs/obs-sceneitem-transition-stop-fields.c.h`,
//! which keeps the calldata read, the active-child removal and the
//! disconnect (naming this same symbol) in C. No layout is mirrored.
use crate::item_transition_stop::{self, Stop};
use core::ffi::c_void;
use core::ptr::NonNull;

unsafe extern "C" {
    fn obs_sceneitem_transition_stop_source(calldata: *mut c_void) -> *mut c_void;
    fn obs_sceneitem_transition_stop_remove(parent: *mut c_void, transition: *mut c_void);
    fn obs_sceneitem_transition_stop_handler(transition: *mut c_void) -> *mut c_void;
    fn obs_sceneitem_transition_stop_disconnect(handler: *mut c_void, parent: *mut c_void);
}

/// A source pointer as the handler passes it on, NULL included.
#[derive(Clone, Copy)]
struct Source(*mut c_void);

/// A source's non-NULL signal handler.
struct Handler(NonNull<c_void>);

/// One signal's calldata.
struct Signal(*mut c_void);

impl Stop for Signal {
    type Source = Source;
    type Handler = Handler;

    fn transition(&self) -> Source {
        // SAFETY: the calldata the signal handler passed in, NULL or live
        // for the call; C reads it as the original's calldata_get_ptr().
        Source(unsafe { obs_sceneitem_transition_stop_source(self.0) })
    }

    fn remove_active_child(&self, parent: Source, child: Source) {
        // SAFETY: the pointers the original passes, unchanged;
        // obs_source_remove_active_child() checks both for NULL.
        unsafe { obs_sceneitem_transition_stop_remove(parent.0, child.0) }
    }

    fn signal_handler(&self, source: Source) -> Option<Handler> {
        // SAFETY: as the original, which hands the calldata's source to
        // obs_source_get_signal_handler(); NULL gives NULL.
        NonNull::new(unsafe { obs_sceneitem_transition_stop_handler(source.0) }).map(Handler)
    }

    fn disconnect(&self, handler: Handler, parent: Source) {
        // SAFETY: a live signal handler just returned by libobs.
        unsafe { obs_sceneitem_transition_stop_disconnect(handler.0.as_ptr(), parent.0) }
    }
}

/// `obs_sceneitem_transition_stop(data, calldata)`: the `"transition_stop"`
/// handler `obs_sceneitem_do_transition()` connects with the scene's source
/// as `data`. Hidden (`rust-hidden.d`), as the C is not `EXPORT`.
///
/// # Safety
/// As the original: called by a signal handler with the data it was
/// connected with and that signal's calldata, whose `"source"` is NULL or a
/// live source.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_sceneitem_transition_stop(data: *mut c_void, calldata: *mut c_void) {
    item_transition_stop::transition_stop(&Signal(calldata), Source(data));
}
