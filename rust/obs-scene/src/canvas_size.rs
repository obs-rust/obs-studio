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

/// The one axis, read under the strong reference and released after it;
/// 0 with nothing else called when the canvas is gone.
fn read<T: CanvasSize>(t: &mut T, weak: T::Weak, axis: fn(&mut T, T::Canvas) -> u32) -> u32 {
    let Some(canvas) = t.upgrade(weak) else {
        return 0;
    };
    let size = axis(t, canvas);
    t.release(canvas);
    size
}

/// `canvas_getwidth(weak)`.
pub fn canvas_width<T: CanvasSize>(t: &mut T, weak: T::Weak) -> u32 {
    read(t, weak, T::base_width)
}

/// `canvas_getheight(weak)`.
pub fn canvas_height<T: CanvasSize>(t: &mut T, weak: T::Weak) -> u32 {
    read(t, weak, T::base_height)
}
