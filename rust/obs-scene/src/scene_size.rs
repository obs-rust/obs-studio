//! `scene_getwidth()` and `scene_getheight()` of `obs-scene-size.c.h`: the
//! `get_width` and `get_height` callbacks of the scene and group source
//! types, behind every `obs_source_get_width()` / `obs_source_get_height()`
//! on a scene or group and the scene's own size-change check in its video
//! tick.
//!
//! The safe core decides which size answers and in which order the original
//! reads them: a custom size (always on for a group) answers the stored size;
//! else a scene on a canvas answers that canvas's base size through its weak
//! reference (0 when the canvas is gone, with no fallback); else the main
//! canvas mix's base size; else 0 (no main mix before the first
//! `obs_reset_video()`, #2253). C keeps the scene's fields, the atomic size
//! loads, the weak canvas read and the main mix behind [`Size`], so no layout
//! is mirrored.

/// Which of the two callbacks: `scene_getwidth()` or `scene_getheight()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// `scene_getwidth()`: `cx`, `base_width`.
    Width,
    /// `scene_getheight()`: `cy`, `base_height`.
    Height,
}

/// The reads of `scene_getwidth()` / `scene_getheight()` for one scene.
pub trait Size {
    /// A non-NULL weak canvas reference, held until it is dropped.
    type Canvas;
    /// `os_atomic_load_bool(&scene->custom_size)`.
    fn custom_size(&mut self) -> bool;
    /// `scene_load_cx(scene)` or `scene_load_cy(scene)`: the stored size.
    fn stored(&mut self, axis: Axis) -> u32;
    /// `scene->source->canvas`; `None` stands for NULL.
    fn canvas(&mut self) -> Option<Self::Canvas>;
    /// `canvas_getwidth(weak)` or `canvas_getheight(weak)`: the canvas's base
    /// size, 0 when the weak reference no longer gives a canvas.
    fn canvas_base(&mut self, canvas: Self::Canvas, axis: Axis) -> u32;
    /// `obs->data.main_canvas->mix != NULL`.
    fn main_mix(&mut self) -> bool;
    /// `obs->data.main_canvas->mix->ovi.base_width` or `base_height`.
    fn main_base(&mut self, axis: Axis) -> u32;
}

/// `scene_getwidth(data)` for [`Axis::Width`], `scene_getheight(data)` for
/// [`Axis::Height`].
pub fn scene_size<T: Size>(scene: &mut T, axis: Axis) -> u32 {
    if scene.custom_size() {
        return scene.stored(axis);
    }
    if let Some(canvas) = scene.canvas() {
        return scene.canvas_base(canvas, axis);
    }
    if scene.main_mix() {
        return scene.main_base(axis);
    }
    0
}
