//! Clearing the background backend's shortcut list
//! (`obs_hotkeys_background_clear_shortcuts`, from
//! `libobs/obs-hotkey-background-clear-shortcuts.c.h`). The shortcuts array
//! stays in C, reached by index; its storage is kept for the next fill.

/// The shortcuts array of a background backend whose hotkey mutex is held.
pub trait Shortcuts {
    /// A shortcut's owned trigger string (may be null in C).
    type Trigger;
    /// Number of shortcuts now.
    fn count(&self) -> usize;
    /// Trigger of shortcut `index` (below `count`).
    fn trigger(&self, index: usize) -> Self::Trigger;
    /// Free one trigger; a missing one is a no-op.
    fn free(&mut self, trigger: Self::Trigger);
    /// Drop every entry, keeping the array's storage.
    fn empty(&mut self);
}

/// Free every shortcut's trigger, then empty the array.
pub fn clear_shortcuts<S: Shortcuts>(shortcuts: &mut S) {
    for index in 0..shortcuts.count() {
        let trigger = shortcuts.trigger(index);
        shortcuts.free(trigger);
    }
    shortcuts.empty();
}
