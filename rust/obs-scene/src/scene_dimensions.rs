//! `get_scene_dimensions()` of `obs-scenes-scene-dimensions.c.h` (#7264): the
//! canvas size a scene item's relative coordinates are measured against, for
//! the position, size and scale conversions of `obs-scene.c.h` and the new
//! item's `scale_ref` in `obs_scene_add_internal()`.
//!
//! It reads the item's parent scene first. An item with no parent, or whose
//! parent is a group with no canvas, answers the main canvas mix's base size,
//! read once (`obs->data.main_canvas`, then its `mix`), and 0x0 when there is
//! no main canvas or no mix yet (#2253). An item of a group that has a canvas
//! answers that canvas's base size through the group's weak reference
//! (`canvas_getwidth()` / `canvas_getheight()`, 0 when the canvas is gone),
//! reading the reference again for each axis, as the original does. Any other
//! item answers its parent scene's size (`scene_getwidth()` /
//! `scene_getheight()`). Each size goes to `float` as C's `(float)` cast does.
//!
//! The safe core decides the branch and the order of the reads. C keeps the
//! item's and scene's fields, the main canvas mix, the weak canvas reads and
//! the scene size callbacks behind [`Dimensions`]. No intentional
//! differences: the original writes `*x` before it reads the height, and the
//! export writes both after; no callee sees the caller's outputs.

/// The reads of `get_scene_dimensions()`.
pub trait Dimensions {
    /// A scene item.
    type Item: Copy;
    /// A scene (a group's own scene included).
    type Scene: Copy;
    /// A non-NULL weak canvas reference, held until it is dropped.
    type Canvas;
    /// A non-NULL video mix.
    type Mix: Copy;

    /// `item->parent`; `None` stands for NULL.
    fn parent(&mut self, item: Self::Item) -> Option<Self::Scene>;
    /// `scene->is_group`.
    fn is_group(&mut self, scene: Self::Scene) -> bool;
    /// `scene->source->canvas`; `None` stands for NULL.
    fn canvas(&mut self, scene: Self::Scene) -> Option<Self::Canvas>;
    /// `obs->data.main_canvas ? obs->data.main_canvas->mix : NULL`.
    fn main_mix(&mut self) -> Option<Self::Mix>;
    /// `mix->ovi.base_width`.
    fn mix_width(&mut self, mix: Self::Mix) -> u32;
    /// `mix->ovi.base_height`.
    fn mix_height(&mut self, mix: Self::Mix) -> u32;
    /// `canvas_getwidth(weak)`: 0 for NULL or a canvas that is gone.
    fn canvas_width(&mut self, canvas: Option<Self::Canvas>) -> u32;
    /// `canvas_getheight(weak)`: 0 for NULL or a canvas that is gone.
    fn canvas_height(&mut self, canvas: Option<Self::Canvas>) -> u32;
    /// `scene_getwidth(scene)`.
    fn scene_width(&mut self, scene: Self::Scene) -> u32;
    /// `scene_getheight(scene)`.
    fn scene_height(&mut self, scene: Self::Scene) -> u32;
}

/// `get_scene_dimensions(item, &x, &y)`: `(x, y)`.
pub fn scene_dimensions<T: Dimensions>(t: &mut T, item: T::Item) -> (f32, f32) {
    let Some(parent) = t.parent(item) else {
        return main_dimensions(t);
    };
    if !t.is_group(parent) {
        return (t.scene_width(parent) as f32, t.scene_height(parent) as f32);
    }
    if t.canvas(parent).is_none() {
        return main_dimensions(t);
    }
    let canvas = t.canvas(parent);
    let x = t.canvas_width(canvas) as f32;
    let canvas = t.canvas(parent);
    (x, t.canvas_height(canvas) as f32)
}

/// The main canvas mix's base size, 0x0 with no main canvas or no mix.
fn main_dimensions<T: Dimensions>(t: &mut T) -> (f32, f32) {
    match t.main_mix() {
        Some(mix) => (t.mix_width(mix) as f32, t.mix_height(mix) as f32),
        None => (0.0, 0.0),
    }
}
