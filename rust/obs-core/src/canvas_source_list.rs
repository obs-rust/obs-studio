//! Canvas source-list membership (`obs_canvas_insert_source` and
//! `obs_canvas_remove_source`, #6604). C keeps the source and canvas layouts,
//! the references, the canvas name table, the signals and the scene
//! enumerations; this decides what runs and in which order.

/// Which canvas signal a membership change sends (`canvas_dosignal_source`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    /// `source_add`, after the source joined the canvas name table.
    Add,
    /// `source_remove`, after it left it.
    Remove,
}

/// Operations on the source, its canvas and the canvas's scenes.
pub trait Host {
    /// A canvas pointer: the caller's, or a strong reference from a weak one.
    type Canvas: Copy;
    type Source: Copy + PartialEq;
    type Scene: Copy;
    type Item: Copy;

    fn flags(&self, canvas: Self::Canvas) -> u32;
    fn is_scene(&mut self, source: Self::Source) -> bool;
    fn get_ref(&mut self, source: Self::Source);
    /// Whether the source still holds a weak canvas reference.
    fn has_canvas(&self, source: Self::Source) -> bool;
    /// Store a new weak reference to `canvas` in the source.
    fn set_weak(&mut self, source: Self::Source, canvas: Self::Canvas);
    fn insert_name(&mut self, canvas: Self::Canvas, source: Self::Source);
    fn signal(&mut self, signal: Signal, canvas: Self::Canvas, source: Self::Source);
    /// The canvas behind the source's weak reference, if it is still alive.
    fn canvas(&mut self, source: Self::Source) -> Option<Self::Canvas>;
    fn release_weak(&mut self, source: Self::Source);
    fn remove_name(&mut self, canvas: Self::Canvas, source: Self::Source);
    /// Whether the source's wait mutex is the canvas's source mutex.
    fn uses_canvas_mutex(&self, source: Self::Source, canvas: Self::Canvas) -> bool;
    /// Point the source's wait mutex back at the global source mutex.
    fn restore_mutex(&mut self, source: Self::Source);
    fn release_source(&mut self, source: Self::Source);
    fn is_group(&mut self, source: Self::Source) -> bool;
    /// `obs_canvas_enum_scenes`: visit each scene source of the canvas.
    fn enum_scenes<F: FnMut(&mut Self, Self::Source)>(&mut self, canvas: Self::Canvas, visit: F);
    /// `obs_scene_from_source`.
    fn scene(&mut self, source: Self::Source) -> Self::Scene;
    /// `obs_scene_enum_items`: visit each item of the scene.
    fn enum_items<F: FnMut(&mut Self, Self::Item)>(&mut self, scene: Self::Scene, visit: F);
    fn item_source(&self, item: Self::Item) -> Self::Source;
    fn remove_item(&mut self, item: Self::Item);
    fn release_canvas(&mut self, canvas: Self::Canvas);
    /// Drop the source's (already released) weak canvas pointer.
    fn clear(&mut self, source: Self::Source);
}

/// Put `source` in `canvas`: hold a scene when the canvas holds scenes, take
/// it out of its previous canvas, then the weak reference, the name table
/// and `source_add`.
pub fn insert_source<H: Host>(host: &mut H, canvas: H::Canvas, source: H::Source) {
    if holds_scene(host, canvas, source) {
        host.get_ref(source);
    }
    if host.has_canvas(source) {
        remove_source(host, source);
    }
    host.set_weak(source, canvas);
    host.insert_name(canvas, source);
    host.signal(Signal::Add, canvas, source);
}

/// Take `source` out of its canvas. The weak reference is released even when
/// the canvas is gone (#2038), and the source's canvas pointer always cleared.
pub fn remove_source<H: Host>(host: &mut H, source: H::Source) {
    let canvas = host.canvas(source);
    host.release_weak(source);
    if let Some(canvas) = canvas {
        host.remove_name(canvas, source);
        // Out of the canvas name list, the source waits on the global source
        // mutex again; the canvas one would dangle once the canvas is freed
        // (#2547).
        if host.uses_canvas_mutex(source, canvas) {
            host.restore_mutex(source);
        }
        host.signal(Signal::Remove, canvas, source);
        // The flags are read after the signal, as the C does.
        if holds_scene(host, canvas, source) {
            host.release_source(source);
        }
        // A group also leaves every other scene of the old canvas.
        if host.is_group(source) {
            host.enum_scenes(canvas, |host, scene_source| {
                let scene = host.scene(scene_source);
                host.enum_items(scene, |host, item| {
                    if host.item_source(item) == source {
                        host.remove_item(item);
                    }
                });
            });
        }
        host.release_canvas(canvas);
    }
    host.clear(source);
}

/// The canvas holds scenes and the source is one (`is_scene` asked only then).
fn holds_scene<H: Host>(host: &mut H, canvas: H::Canvas, source: H::Source) -> bool {
    crate::canvas_rules::holds_scenes(host.flags(canvas)) && host.is_scene(source)
}
