//! Stored transition replacement under the parent's video and audio locks.
//!
//! The render thread reads an item's show/hide transition under the parent
//! scene's video lock (#6509) and the audio thread under its audio lock
//! (#7772), so the pointer is swapped under both, taken in the order of
//! `full_lock()`, and the old reference is released only after unlocking.
//!
//! One intentional difference: the C takes the video lock only, so it can
//! free a transition that `scene_audio_render()` is still using.

/// Access to one item, with reference operations supplied by its owner.
pub trait Item {
    type Source: Copy;
    type Parent;
    fn transition(&self, show: bool) -> Option<Self::Source>;
    fn release(&mut self, source: Self::Source);
    fn get_ref(&mut self, source: Option<Self::Source>) -> Option<Self::Source>;
    /// Take the lock the render thread reads the transitions under.
    fn lock(&mut self) -> Self::Parent;
    fn unlock(&mut self, parent: Self::Parent);
    /// Take the lock the audio thread reads the transitions under. Only while
    /// `lock` is held: video, then audio.
    fn audio_lock(&mut self, parent: &Self::Parent);
    fn audio_unlock(&mut self, parent: &Self::Parent);
    fn store_transition(&mut self, show: bool, source: Option<Self::Source>);
    fn store_duration(&mut self, show: bool, duration: u32);
}

/// Replace only the selected transition; absent items do nothing.
///
/// The new reference is taken first and the old one released last, both
/// outside the locks: a release can destroy the source and call into a plugin.
pub fn set_transition<I: Item>(item: Option<&mut I>, show: bool, source: Option<I::Source>) {
    let Some(item) = item else {
        return;
    };
    let replacement = item.get_ref(source);
    let parent = item.lock();
    item.audio_lock(&parent);
    let old = item.transition(show);
    item.store_transition(show, replacement);
    item.audio_unlock(&parent);
    item.unlock(parent);
    if let Some(old) = old {
        item.release(old);
    }
}

/// Store the complete unsigned duration; absent items do nothing.
pub fn set_duration<I: Item>(item: Option<&mut I>, show: bool, duration: u32) {
    if let Some(item) = item {
        item.store_duration(show, duration);
    }
}
