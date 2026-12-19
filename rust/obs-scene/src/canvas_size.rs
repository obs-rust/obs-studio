//! The weak canvas size reads of `obs-scenes-canvas-size.c.h` (#7348):
//! `canvas_getwidth()` and `canvas_getheight()`, the base size of the canvas
//! behind a scene source's weak canvas reference, which `scene_getwidth()`,
//! `scene_getheight()` ([`crate::scene_size`]) and `get_scene_dimensions()`
//! ([`crate::scene_dimensions`]) read.
//!
//! Each upgrades the weak reference (`obs_weak_canvas_get_canvas()`) and
//! answers 0 when the canvas is gone, with nothing else read. Otherwise it
//! reads the one axis (`canvas->ovi.base_width` or `base_height`), then
//! releases the strong reference it took (`obs_canvas_release()`), after the
//! read. C keeps the canvas calls and the `ovi` field behind [`CanvasSize`].
//! No intentional differences.

/// The reads of the canvas size reads.
pub trait CanvasSize {
    /// A weak canvas reference.
    type Weak: Copy;
    /// A strong canvas reference.
    type Canvas: Copy;

    /// `obs_weak_canvas_get_canvas(weak)`; `None` for NULL.
    fn upgrade(&mut self, weak: Self::Weak) -> Option<Self::Canvas>;
    /// `canvas->ovi.base_width`.
    fn base_width(&mut self, canvas: Self::Canvas) -> u32;
    /// `canvas->ovi.base_height`.
    fn base_height(&mut self, canvas: Self::Canvas) -> u32;
    /// `obs_canvas_release(canvas)`.
    fn release(&mut self, canvas: Self::Canvas);
}

/// `canvas_getwidth(weak)`.
pub fn canvas_width<T: CanvasSize>(t: &mut T, weak: T::Weak) -> u32 {
    let _ = (t, weak);
    todo!("#7348")
}

/// `canvas_getheight(weak)`.
pub fn canvas_height<T: CanvasSize>(t: &mut T, weak: T::Weak) -> u32 {
    let _ = (t, weak);
    todo!("#7348")
}
