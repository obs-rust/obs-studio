//! The weak canvas size reads of `obs-scenes-canvas-size.c.h` (#7348):
//! `canvas_getwidth()` and `canvas_getheight()`, the base size of the canvas
//! behind a scene source's weak canvas reference, which `scene_getwidth()`,
//! `scene_getheight()` ([`crate::scene_size`]) and `get_scene_dimensions()`
//! ([`crate::scene_dimensions`]) read.
//!
//! Each answers 0 when the canvas is gone, with nothing else read, and the one
//! axis otherwise (`canvas->ovi.base_width` or `base_height`). C keeps the
//! canvas's fields behind [`CanvasSize`].
//!
//! Intentional difference (#7763): the C took a strong reference for the read,
//! so the read could release the last one and destroy the canvas under its
//! caller's locks. Here the read takes none; it runs inside the gate that the
//! canvas's destroy waits for. Only a second thread can tell the difference.

/// The reads of the canvas size reads.
pub trait CanvasSize {
    /// A weak canvas reference.
    type Weak: Copy;
    /// A canvas that has an owner, valid while the [`Self::Reading`] is.
    type Canvas: Copy;
    /// Keeps a canvas that has an owner from being freed.
    type Reading;

    /// Enter the gate (`obs_core::canvas_size_gate`).
    fn enter(&mut self) -> Self::Reading;
    /// The canvas, if it still has an owner; `None` for NULL.
    fn live(&mut self, weak: Self::Weak) -> Option<Self::Canvas>;
    /// `canvas->ovi.base_width`.
    fn base_width(&mut self, canvas: Self::Canvas) -> u32;
    /// `canvas->ovi.base_height`.
    fn base_height(&mut self, canvas: Self::Canvas) -> u32;
}

/// The one axis, read inside the gate; 0 when the canvas is gone.
fn read<T: CanvasSize>(t: &mut T, weak: T::Weak, axis: fn(&mut T, T::Canvas) -> u32) -> u32 {
    let _reading = t.enter();
    match t.live(weak) {
        Some(canvas) => axis(t, canvas),
        None => 0,
    }
}

/// `canvas_getwidth(weak)`.
pub fn canvas_width<T: CanvasSize>(t: &mut T, weak: T::Weak) -> u32 {
    read(t, weak, T::base_width)
}

/// `canvas_getheight(weak)`.
pub fn canvas_height<T: CanvasSize>(t: &mut T, weak: T::Weak) -> u32 {
    read(t, weak, T::base_height)
}
