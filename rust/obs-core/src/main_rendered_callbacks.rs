//! Main-rendered callback registration over the C-owned array and the
//! recursive draw lock (`libobs/obs-main-rendered-callbacks.c.h`).
//!
//! New registrations occupy index zero. The render thread dispatches
//! `rendered_callbacks` from index zero after the main texture is rendered,
//! so the newest registration runs first. Removal erases only the first stored
//! function/parameter pair (the newest duplicate); an absent pair is a no-op.
//! The same recursive `draw_callbacks_mutex` covers each operation and the
//! whole C dispatch, so a callback may reenter registration. The storage
//! policy is the one tick registration already uses; this port changes
//! registration only, not dispatch.

pub use crate::tick_callbacks::Registry;

/// Add without deduplicating, while holding the existing C recursive mutex.
pub fn add<R: Registry>(registry: &mut R, entry: R::Entry) {
    let _ = (registry, entry);
    todo!("#6327 GREEN")
}

/// Remove the first stored matching pair; missing entries are harmless.
pub fn remove<R: Registry>(registry: &mut R, entry: R::Entry) {
    let _ = (registry, entry);
    todo!("#6327 GREEN")
}
