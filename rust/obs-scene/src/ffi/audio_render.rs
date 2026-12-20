//! `scene_audio_render()` over the private adapter
//! `libobs/obs-scenes-audio-render-fields.c.h`, which keeps the scenes',
//! items' and sources' fields, the audio mutex, the volume buffer and the
//! output (on the caller's stack), `scene_transition_active()`,
//! `apply_scene_item_volume()`, `process_all_audio_actions()`, the source
//! audio calls and the mixing in C. No layout is mirrored: the scene, the
//! items, the sources and the context stay opaque.
use crate::audio_window::Child;
use crate::scene_audio_render::{self, AudioRender};
use core::ffi::{c_int, c_void};

unsafe extern "C" {
    fn obs_scene_audio_render_lock(scene: *mut c_void);
    fn obs_scene_audio_render_unlock(scene: *mut c_void);
    fn obs_scene_audio_render_first_item(scene: *const c_void) -> *mut c_void;
    fn obs_scene_audio_render_next(item: *const c_void) -> *mut c_void;
    fn obs_scene_audio_render_visible(item: *const c_void) -> bool;
    fn obs_scene_audio_render_show_active(item: *const c_void) -> bool;
    fn obs_scene_audio_render_hide_active(item: *const c_void) -> bool;
    fn obs_scene_audio_render_child_source(item: *const c_void, child: c_int) -> *mut c_void;
    fn obs_scene_audio_render_pending(source: *const c_void) -> bool;
    fn obs_scene_audio_render_timestamp(source: *const c_void) -> u64;
    fn obs_scene_audio_render_process_all(item: *mut c_void, sample_rate: usize);
    fn obs_scene_audio_render_apply_volume(
        ctx: *mut c_void,
        item: *mut c_void,
        timestamp: u64,
        sample_rate: usize,
    ) -> bool;
    fn obs_scene_audio_render_mix(
        ctx: *mut c_void,
        source: *const c_void,
        pos: usize,
        count: usize,
        apply_buf: bool,
    );
    fn obs_scene_audio_render_set_ts_out(ctx: *mut c_void, timestamp: u64);
}

/// The scene the caller passed.
#[derive(Clone, Copy)]
struct Scene(*mut c_void);

/// An item of the scene's list, as the adapter read it.
#[derive(Clone, Copy)]
struct Item(*mut c_void);

/// A child source of an item, as the adapter read it (it may be NULL: an
/// item with no transition set; the source calls refuse it as the original
/// did).
#[derive(Clone, Copy)]
struct Source(*mut c_void);

fn non_null(ptr: *mut c_void) -> Option<Item> {
    (!ptr.is_null()).then_some(Item(ptr))
}

/// `enum obs_scene_audio_window_child` (`obs-scene-audio-window.h`).
fn child_value(child: Child) -> c_int {
    match child {
        Child::Source => 0,
        Child::Show => 1,
        Child::Hide => 2,
    }
}

/// The adapter, with the caller's volume buffer, output, mixers, channels
/// and `ts_out`.
struct Live {
    ctx: *mut c_void,
}

// SAFETY (every call below): the scene is the live one the caller passed,
// on the audio thread; every item is one the adapter just read from its
// list under its audio lock, and every source one the adapter just read
// from such an item, passed on unchanged and in the original's order; the
// context is the caller's, live for the whole render.
impl AudioRender for Live {
    type Scene = Scene;
    type Item = Item;
    type Source = Source;

    fn audio_lock(&mut self, scene: Scene) {
        // SAFETY: see the impl.
        unsafe { obs_scene_audio_render_lock(scene.0) }
    }

    fn audio_unlock(&mut self, scene: Scene) {
        // SAFETY: see the impl; the core took the lock.
        unsafe { obs_scene_audio_render_unlock(scene.0) }
    }

    fn first_item(&mut self, scene: Scene) -> Option<Item> {
        // SAFETY: see the impl.
        non_null(unsafe { obs_scene_audio_render_first_item(scene.0) })
    }

    fn next(&mut self, item: Item) -> Option<Item> {
        // SAFETY: see the impl.
        non_null(unsafe { obs_scene_audio_render_next(item.0) })
    }

    fn visible(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_audio_render_visible(item.0) }
    }

    fn show_active(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_audio_render_show_active(item.0) }
    }

    fn hide_active(&mut self, item: Item) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_audio_render_hide_active(item.0) }
    }

    fn child_source(&mut self, item: Item, child: Child) -> Source {
        // SAFETY: see the impl.
        Source(unsafe { obs_scene_audio_render_child_source(item.0, child_value(child)) })
    }

    fn audio_pending(&mut self, source: Source) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_scene_audio_render_pending(source.0) }
    }

    fn audio_timestamp(&mut self, source: Source) -> u64 {
        // SAFETY: see the impl.
        unsafe { obs_scene_audio_render_timestamp(source.0) }
    }

    fn process_all_audio_actions(&mut self, item: Item, sample_rate: usize) {
        // SAFETY: see the impl.
        unsafe { obs_scene_audio_render_process_all(item.0, sample_rate) }
    }

    fn apply_volume(&mut self, item: Item, timestamp: u64, sample_rate: usize) -> bool {
        // SAFETY: see the impl; the buffer is the context's.
        unsafe { obs_scene_audio_render_apply_volume(self.ctx, item.0, timestamp, sample_rate) }
    }

    fn mix(&mut self, source: Source, pos: usize, count: usize, apply_buf: bool) {
        // SAFETY: see the impl; the window is item_mix's, inside the tick.
        unsafe { obs_scene_audio_render_mix(self.ctx, source.0, pos, count, apply_buf) }
    }

    fn set_ts_out(&mut self, timestamp: u64) {
        // SAFETY: see the impl.
        unsafe { obs_scene_audio_render_set_ts_out(self.ctx, timestamp) }
    }
}

/// `scene_audio_render(data, ts_out, audio_output, mixers, channels,
/// sample_rate)`: hidden (`rust-hidden.d`); the static
/// `scene_audio_render()` of `obs-scenes-audio-render-fields.c.h`, the
/// scene and group source types' `.audio_render`, calls it with its context
/// (the volume buffer, `ts_out`, the output, the mixers and the channels)
/// on its own stack. The arguments the context carries are passed too, for
/// the C reference's signature, and read from the context.
///
/// # Safety
/// As the original: `data` is a live scene, on the audio thread; `ctx` is
/// the adapter's context for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_scene_audio_render_run(
    ctx: *mut c_void,
    data: *mut c_void,
    _ts_out: *mut u64,
    _audio_output: *mut c_void,
    _mixers: u32,
    _channels: usize,
    sample_rate: usize,
) -> bool {
    scene_audio_render::audio_render(&mut Live { ctx }, Scene(data), sample_rate)
}
