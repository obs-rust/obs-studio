//! Canvas scene lookup by name (`obs_canvas_get_scene_by_name()`).

/// Operations performed by `obs_canvas_get_scene_by_name()`, in the C order.
pub trait Host {
    /// Opaque canvas handle (may represent NULL).
    type Canvas: Copy;
    /// Borrowed name (may represent NULL).
    type Name: Copy;
    /// Opaque non-NULL source handle.
    type Source: Copy;
    /// Opaque non-NULL scene handle.
    type Scene: Copy;

    /// Look up a source on `canvas` by `name`, returning a retained reference if found.
    fn get_source_by_name(
        &mut self,
        canvas: Self::Canvas,
        name: Self::Name,
    ) -> Option<Self::Source>;

    /// Borrow the scene for `source` (`obs_scene_from_source(source)`), if `source` is a scene.
    fn scene_from_source(&mut self, source: Option<Self::Source>) -> Option<Self::Scene>;

    /// Release `source` (`obs_source_release(source)`), no-op for `None`.
    fn release_source(&mut self, source: Option<Self::Source>);
}

/// Look up a scene by name on `canvas`, retaining one reference on success and
/// releasing any non-scene lookup reference on failure.
pub fn get_scene_by_name<H: Host>(
    host: &mut H,
    canvas: H::Canvas,
    name: H::Name,
) -> Option<H::Scene> {
    let source = host.get_source_by_name(canvas, name);
    match host.scene_from_source(source) {
        Some(scene) => Some(scene),
        None => {
            host.release_source(source);
            None
        }
    }
}
