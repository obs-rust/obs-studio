//! Thin bridge for `obs_canvas_insert_source` and `obs_canvas_remove_source`
//! (#6604): C owns the source and canvas layouts, the references, the signals
//! and the scene enumerations, reached through the private adapters of
//! `obs-canvas-source-list-fields.c.h`; [`canvas_sources`] owns the list. Rust
//! orders them.
use core::ffi::{c_char, c_void};
use core::ptr::NonNull;

use crate::canvas_source_list::{self, Host, Signal};
use crate::ffi::canvas_sources::{self, CanvasSources};

unsafe extern "C" {
    fn obs_canvas_source_list_is_scene(source: *const c_void) -> bool;
    fn obs_canvas_source_list_get_ref(source: *mut c_void);
    fn obs_canvas_source_list_has_canvas(source: *const c_void) -> bool;
    fn obs_canvas_source_list_set_weak(source: *mut c_void, canvas: *mut c_void);
    fn obs_canvas_source_list_canvas_ref(canvas: *mut c_void) -> *mut c_void;
    fn obs_canvas_source_list_is_private(source: *const c_void) -> bool;
    fn obs_canvas_source_list_signal(
        signal: *const c_char,
        canvas: *mut c_void,
        source: *mut c_void,
    );
    fn obs_canvas_source_list_weak(source: *const c_void) -> *mut c_void;
    fn obs_canvas_source_list_canvas(weak: *mut c_void) -> *mut c_void;
    fn obs_canvas_source_list_release_weak(weak: *mut c_void);
    fn obs_canvas_source_list_release_source(source: *mut c_void);
    fn obs_canvas_source_list_is_group(source: *const c_void) -> bool;
    fn obs_canvas_source_list_enum_scenes(
        canvas: *mut c_void,
        callback: unsafe extern "C" fn(*mut c_void, *mut c_void) -> bool,
        param: *mut c_void,
    );
    fn obs_canvas_source_list_scene(source: *const c_void) -> *mut c_void;
    fn obs_canvas_source_list_enum_items(
        scene: *mut c_void,
        callback: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> bool,
        param: *mut c_void,
    );
    fn obs_canvas_source_list_item_source(item: *const c_void) -> *mut c_void;
    fn obs_canvas_source_list_remove_item(item: *mut c_void);
    fn obs_canvas_source_list_release_canvas(canvas: *mut c_void);
    fn obs_canvas_source_list_clear(source: *mut c_void, weak: *mut c_void);
}

struct Libobs;

/// A handle of the C ABI, which its caller must not pass as NULL.
fn object(object: *mut c_void) -> NonNull<c_void> {
    NonNull::new(object).expect("a NULL canvas or source")
}

impl Host for Libobs {
    type Canvas = *mut c_void;
    type Weak = *mut c_void;
    type Source = *mut c_void;
    type Scene = *mut c_void;
    type Item = *mut c_void;

    fn flags(&self, canvas: *mut c_void) -> u32 {
        // SAFETY: the caller's canvas, or the reference this call took, is live.
        unsafe { super::canvas_flags_getter::obs_canvas_get_flags(canvas) }
    }
    fn is_scene(&mut self, source: *mut c_void) -> bool {
        // SAFETY: the caller keeps the source live.
        unsafe { obs_canvas_source_list_is_scene(source) }
    }
    fn get_ref(&mut self, source: *mut c_void) {
        // SAFETY: as obs_source_get_ref on a source the caller, or the
        // enumeration that visits it, holds a reference on: it cannot fail.
        unsafe { obs_canvas_source_list_get_ref(source) }
    }
    fn has_canvas(&self, source: *mut c_void) -> bool {
        // SAFETY: the caller keeps the source live.
        unsafe { obs_canvas_source_list_has_canvas(source) }
    }
    fn set_weak(&mut self, source: *mut c_void, canvas: *mut c_void) {
        // SAFETY: the caller keeps the source and the canvas live.
        unsafe { obs_canvas_source_list_set_weak(source, canvas) }
    }
    fn hold_canvas(&mut self, canvas: *mut c_void) -> Option<*mut c_void> {
        // SAFETY: the caller keeps the canvas live until now.
        let canvas = unsafe { obs_canvas_source_list_canvas_ref(canvas) };
        (!canvas.is_null()).then_some(canvas)
    }
    fn list(&mut self, canvas: *mut c_void, source: *mut c_void) {
        // SAFETY: both are live. The source has left its previous canvas's list.
        let duplicate = unsafe {
            let list = CanvasSources::lock(object(canvas));
            list.insert(object(source))
        };
        if let Some(duplicate) = duplicate {
            duplicate.log();
        }
    }
    fn signal(&mut self, signal: Signal, canvas: *mut c_void, source: *mut c_void) {
        let name = match signal {
            Signal::Add => c"source_add",
            Signal::Remove => c"source_remove",
        };
        // SAFETY: a static name; the canvas and the source are live.
        unsafe { obs_canvas_source_list_signal(name.as_ptr(), canvas, source) }
    }
    fn weak(&mut self, source: *mut c_void) -> *mut c_void {
        // SAFETY: the source is live; the adapter takes a reference under the
        // lock the source's own one is dropped under.
        unsafe { obs_canvas_source_list_weak(source) }
    }
    fn canvas(&mut self, weak: *mut c_void) -> Option<*mut c_void> {
        // SAFETY: NULL, or the reference `weak()` took.
        let canvas = unsafe { obs_canvas_source_list_canvas(weak) };
        (!canvas.is_null()).then_some(canvas)
    }
    fn release_weak(&mut self, weak: *mut c_void) {
        // SAFETY: drops the reference `weak()` took (NULL is accepted).
        unsafe { obs_canvas_source_list_release_weak(weak) }
    }
    fn unlist(&mut self, canvas: *mut c_void, source: *mut c_void) -> bool {
        // SAFETY: this call holds the canvas reference; the source is live.
        unsafe {
            CanvasSources::lock(object(canvas)).remove(object(source))
                || obs_canvas_source_list_is_private(source)
        }
    }
    fn leave_dying(&mut self, source: *mut c_void, weak: *mut c_void) -> bool {
        // SAFETY: the source is live, and this call holds `weak`. The two reads
        // are of a source and a canvas that are not freed, and call nothing.
        unsafe {
            canvas_sources::leave_dying(object(source), weak, |canvas| {
                crate::canvas_rules::holds_scenes(super::canvas_flags_getter::obs_canvas_get_flags(
                    canvas.as_ptr(),
                )) && obs_canvas_source_list_is_scene(source)
            })
        }
        .unwrap_or(false)
    }
    fn release_source(&mut self, source: *mut c_void) {
        // SAFETY: drops the reference the canvas held on the scene, or the
        // one `get_ref()` took.
        unsafe { obs_canvas_source_list_release_source(source) }
    }
    fn is_group(&mut self, source: *mut c_void) -> bool {
        // SAFETY: the source is live.
        unsafe { obs_canvas_source_list_is_group(source) }
    }
    fn enum_scenes<F: FnMut(&mut Self, *mut c_void)>(&mut self, canvas: *mut c_void, visit: F) {
        struct Context<'a, F> {
            host: &'a mut Libobs,
            visit: F,
        }
        unsafe extern "C" fn callback<F: FnMut(&mut Libobs, *mut c_void)>(
            param: *mut c_void,
            source: *mut c_void,
        ) -> bool {
            // SAFETY: the enumeration synchronously passes this call's own
            // context and a live scene source; neither is kept.
            let context = unsafe { &mut *param.cast::<Context<'_, F>>() };
            (context.visit)(context.host, source);
            true
        }
        let mut context = Context { host: self, visit };
        // SAFETY: this call holds the canvas reference; the callbacks run
        // synchronously.
        unsafe {
            obs_canvas_source_list_enum_scenes(canvas, callback::<F>, (&raw mut context).cast());
        }
    }
    fn scene(&mut self, source: *mut c_void) -> *mut c_void {
        // SAFETY: the reference `get_ref()` took keeps the scene source live.
        unsafe { obs_canvas_source_list_scene(source) }
    }
    fn enum_items<F: FnMut(&mut Self, *mut c_void)>(&mut self, scene: *mut c_void, visit: F) {
        struct Context<'a, F> {
            host: &'a mut Libobs,
            visit: F,
        }
        unsafe extern "C" fn callback<F: FnMut(&mut Libobs, *mut c_void)>(
            _scene: *mut c_void,
            item: *mut c_void,
            param: *mut c_void,
        ) -> bool {
            // SAFETY: the enumeration synchronously passes this call's own
            // context and an item it keeps live through the callback.
            let context = unsafe { &mut *param.cast::<Context<'_, F>>() };
            (context.visit)(context.host, item);
            true
        }
        let mut context = Context { host: self, visit };
        // SAFETY: the scene comes from a live scene source (NULL is accepted
        // by obs_scene_enum_items); the callbacks run synchronously.
        unsafe {
            obs_canvas_source_list_enum_items(scene, callback::<F>, (&raw mut context).cast());
        }
    }
    fn item_source(&self, item: *mut c_void) -> *mut c_void {
        // SAFETY: the enumeration keeps the item live.
        unsafe { obs_canvas_source_list_item_source(item) }
    }
    fn remove_item(&mut self, item: *mut c_void) {
        // SAFETY: as obs_sceneitem_remove on a live item during enumeration.
        unsafe { obs_canvas_source_list_remove_item(item) }
    }
    fn release_canvas(&mut self, canvas: *mut c_void) {
        // SAFETY: drops the reference `canvas()` took.
        unsafe { obs_canvas_source_list_release_canvas(canvas) }
    }
    fn clear(&mut self, source: *mut c_void, weak: *mut c_void) {
        // SAFETY: the source is live, and `weak` is still held, so its
        // address cannot be another canvas's control.
        unsafe { obs_canvas_source_list_clear(source, weak) }
    }
}

/// The insert over the production adapters, what the export runs.
///
/// # Safety
/// `canvas` and `source` are live, under the original API rules.
pub unsafe fn insert_source_bridge(canvas: *mut c_void, source: *mut c_void) {
    canvas_source_list::insert_source(&mut Libobs, canvas, source);
}

/// The remove over the production adapters, what the export runs.
///
/// # Safety
/// `source` is live, under the original API rules.
pub unsafe fn remove_source_bridge(source: *mut c_void) {
    canvas_source_list::remove_source(&mut Libobs, source);
}

/// `obs_canvas_insert_source` (hidden; `obs-internal.h`).
///
/// # Safety
/// As [`insert_source_bridge`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_insert_source(canvas: *mut c_void, source: *mut c_void) {
    // SAFETY: the caller upholds the bridge's contract.
    unsafe { insert_source_bridge(canvas, source) }
}

/// `obs_canvas_remove_source` (hidden; `obs-internal.h`).
///
/// # Safety
/// As [`remove_source_bridge`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_canvas_remove_source(source: *mut c_void) {
    // SAFETY: the caller upholds the bridge's contract.
    unsafe { remove_source_bridge(source) }
}
