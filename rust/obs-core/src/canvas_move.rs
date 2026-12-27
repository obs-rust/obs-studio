//! Scene-first canvas migration over the existing host ownership/enumeration seams.

/// Storage and item lifetimes remain owned by libobs.
pub trait Host: Sized {
    type Handle: Copy;
    fn scene_source(&self, scene: Self::Handle) -> Self::Handle;
    fn item_source(&self, item: Self::Handle) -> Self::Handle;
    fn is_group(&self, source: Self::Handle) -> bool;
    /// A new reference to the source, or `None` when it is being destroyed.
    fn get_ref(&mut self, source: Self::Handle) -> Option<Self::Handle>;
    fn release(&mut self, source: Self::Handle);
    fn remove_source(&mut self, source: Self::Handle);
    fn insert_source(&mut self, canvas: Self::Handle, source: Self::Handle);
    fn enumerate_items<F: FnMut(&mut Self, Self::Handle)>(&mut self, scene: Self::Handle, visit: F);
}

/// Remove and insert the scene, then its current groups in the scene's order.
///
/// The groups are collected, each with a reference, while the scene is
/// locked, and move after it is unlocked: leaving a canvas locks that
/// canvas's scenes, which must not happen inside this scene's lock (#8021).
pub fn move_scene<H: Host>(host: &mut H, scene: H::Handle, dst: H::Handle) {
    let source = host.scene_source(scene);
    host.remove_source(source);
    host.insert_source(dst, source);
    let mut groups = Vec::new();
    host.enumerate_items(scene, |host, item| {
        let source = host.item_source(item);
        if host.is_group(source) {
            groups.extend(host.get_ref(source));
        }
    });
    for group in groups {
        host.remove_source(group);
        host.insert_source(dst, group);
        host.release(group);
    }
}
