//! `obs_sceneitem_set_visible`: the user-facing show/hide request. It starts
//! the item's show or hide transition (and its visible group children's),
//! stores the requested visibility, takes the first active reference, tells
//! the parent scene, then either queues a timed audio action or applies the
//! visibility at once. The transition, signal payload and audio queue stay in
//! C behind one operation each.

/// Native operations on a group child, as the original enum callback uses them.
pub trait GroupChild {
    /// The child's requested visibility (`obs_sceneitem_visible`).
    fn visible(&self) -> bool;
    /// Start the child's show or hide transition (`obs_sceneitem_do_transition`).
    fn do_transition(&mut self, visible: bool);
}

/// The group enumeration callback: only a child that is currently visible
/// gets the transition; a NULL child is skipped. Enumeration always continues.
pub fn transition_child(child: Option<&mut impl GroupChild>, visible: bool) -> bool {
    if let Some(child) = child
        && child.visible()
    {
        child.do_transition(visible);
    }
    true
}

/// Native operations on a live item, without borrowing its private layout.
pub trait VisibleItem {
    /// The audio action timestamp (`os_gettime_ns`), taken before any check.
    fn now(&mut self) -> u64;
    /// Atomically load the requested visibility.
    fn user_visible(&self) -> bool;
    /// Whether the item still has a parent scene.
    fn has_parent(&self) -> bool;
    /// Start this item's show or hide transition.
    fn do_transition(&mut self, visible: bool);
    /// Whether the item is a group.
    fn is_group(&self) -> bool;
    /// Enumerate the group's children, calling [`transition_child`] on each.
    fn transition_group_children(&mut self, visible: bool);
    /// Atomically store the requested visibility.
    fn set_user_visible(&mut self, visible: bool);
    /// Atomically increment the active references; true when the new count
    /// is exactly one (the first reference).
    fn take_active_ref(&mut self) -> bool;
    /// Atomically decrement the active references.
    fn dec_active_refs(&mut self);
    /// Add the source to the parent's active children; false on failure.
    fn add_active_child(&mut self) -> bool;
    /// Signal `item_visible` on the parent scene.
    fn signal_visible(&mut self, visible: bool);
    /// Whether the item's source has audio or is a composite.
    fn has_audio(&self) -> bool;
    /// Queue a timed audio action under the item's actions mutex.
    fn push_audio_action(&mut self, visible: bool, timestamp: u64);
    /// Apply the visibility at once (`obs_sceneitem_set_visibility`).
    fn set_visibility(&mut self, visible: bool);
}

/// Request a visibility change. A NULL item (`None`), an unchanged request
/// and an item without a parent return false. A failed active-child insert
/// gives the reference back and returns false with the requested visibility
/// already stored and no signal (characterized, not endorsed).
pub fn set_visible(item: Option<&mut impl VisibleItem>, visible: bool) -> bool {
    let Some(item) = item else {
        return false;
    };
    let timestamp = item.now();
    if item.user_visible() == visible || !item.has_parent() {
        return false;
    }
    item.do_transition(visible);
    if item.is_group() {
        item.transition_group_children(visible);
    }
    item.set_user_visible(visible);
    if visible && item.take_active_ref() && !item.add_active_child() {
        item.dec_active_refs();
        return false;
    }
    item.signal_visible(visible);
    if item.has_audio() {
        item.push_audio_action(visible, timestamp);
    } else {
        item.set_visibility(visible);
    }
    true
}
