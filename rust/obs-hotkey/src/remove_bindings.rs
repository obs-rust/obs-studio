//! Binding removal for one hotkey id (`obs_hotkey_seam_remove_bindings`,
//! from `libobs/obs-hotkey-remove-bindings.c.h`). The bindings array stays
//! in C; it is reached by index, read again after every release because a
//! release runs the hotkey's callback, which may grow, move or shrink it.

/// The bindings array of a locked hotkey registry, by index.
pub trait Bindings {
    /// Number of bindings now.
    fn count(&self) -> usize;
    /// Hotkey id of binding `index` (below `count`).
    fn hotkey_id(&self, index: usize) -> usize;
    /// Whether binding `index` (below `count`) is pressed.
    fn pressed(&self, index: usize) -> bool;
    /// Release binding `index` (below `count`): clears its pressed flag, then
    /// may run the hotkey's callback, which may change the array.
    fn release(&mut self, index: usize);
    /// Copy binding `from` over binding `to` (`to < from < count`).
    fn move_binding(&mut self, from: usize, to: usize);
    /// Keep only the first `len` bindings (`len` at most the current count).
    fn truncate(&mut self, len: usize);
}

/// Release the pressed bindings of `id` one at a time, rescanning from the
/// start after each release. A release clears the pressed flag first, so
/// this ends.
pub fn release_bindings<B: Bindings>(bindings: &mut B, id: usize) {
    while let Some(index) =
        (0..bindings.count()).find(|&i| bindings.hotkey_id(i) == id && bindings.pressed(i))
    {
        bindings.release(index);
    }
}

/// Release, then remove every binding of `id` in one pass with no callback
/// running, keeping the others in order (#6516). True if any was removed.
pub fn remove_bindings<B: Bindings>(bindings: &mut B, id: usize) -> bool {
    release_bindings(bindings, id);

    let num = bindings.count();
    let mut kept = 0;
    for i in 0..num {
        if bindings.hotkey_id(i) == id {
            continue;
        }
        if kept != i {
            bindings.move_binding(i, kept);
        }
        kept += 1;
    }

    bindings.truncate(kept);
    kept != num
}
