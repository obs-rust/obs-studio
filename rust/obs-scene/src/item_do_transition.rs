//! `obs_sceneitem_do_transition` of `obs-sceneitem-do-transition.c.h`, with
//! its static helper `stop_item_transition()`: starts an item's show
//! (`visible`) or hide transition, after force-stopping and clearing the
//! item's running transitions.
//!
//! The safe core decides the order of the original's libobs calls; C keeps
//! the item's fields, the running check and every call behind [`Transition`].
//!
//! Intentional difference: the original reads the slots and the transition
//! with no lock and no reference, so another thread that replaces the
//! transition with `obs_sceneitem_set_transition()` could release its last
//! reference while this one still used it (#7783). Here [`Transition::slot`]
//! and [`Transition::transition`] give references, read under the lock the
//! setter swaps the slot under, and each is released after its last use.

/// The libobs calls of `obs_sceneitem_do_transition()`, for one item.
pub trait Transition {
    /// A source as the original passes it on; NULL is a value too.
    type Source: Copy;
    /// A source's signal handler.
    type Handler;
    /// A reference to `item->show_transition` (`show`) or
    /// `item->hide_transition`, NULL included, taken under the parent's
    /// video lock; [`Transition::release`] gives it back.
    fn slot(&self, show: bool) -> Self::Source;
    /// `obs_source_release(transition)`, NULL included.
    fn release(&self, transition: Self::Source);
    /// `scene_transition_active(transition)`: false for NULL.
    fn running(&self, transition: Self::Source) -> bool;
    /// `obs_transition_force_stop(transition)`.
    fn force_stop(&self, transition: Self::Source);
    /// `obs_transition_clear(transition)`.
    fn clear(&self, transition: Self::Source);
    /// A reference to `obs_sceneitem_get_transition(item, visible)`, taken
    /// under the parent's video lock; `None` for NULL.
    fn transition(&self, visible: bool) -> Option<Self::Source>;
    /// `obs_sceneitem_get_transition_duration(item, visible)`.
    fn duration(&self, visible: bool) -> u32;
    /// `item->source`.
    fn source(&self) -> Self::Source;
    /// `obs_source_get_width(source)`.
    fn width(&self, source: Self::Source) -> u32;
    /// `obs_source_get_height(source)`.
    fn height(&self, source: Self::Source) -> u32;
    /// `obs_transition_set_size(transition, cx, cy)`.
    fn set_size(&self, transition: Self::Source, cx: u32, cy: u32);
    /// `obs_transition_set_alignment(transition, OBS_ALIGN_CENTER)`.
    fn center(&self, transition: Self::Source);
    /// `obs_transition_set_scale_type(transition,
    /// OBS_TRANSITION_SCALE_ASPECT)`.
    fn scale_aspect(&self, transition: Self::Source);
    /// `obs_scene_get_source(obs_sceneitem_get_scene(item))`.
    fn parent(&self) -> Self::Source;
    /// `obs_source_add_active_child(parent, child)`.
    fn add_active_child(&self, parent: Self::Source, child: Self::Source);
    /// `obs_source_get_signal_handler(source)`; `None` for NULL.
    fn signal_handler(&self, source: Self::Source) -> Option<Self::Handler>;
    /// `signal_handler_connect(handler, "transition_stop",
    /// obs_sceneitem_transition_stop, parent)`.
    fn connect(&self, handler: Self::Handler, parent: Self::Source);
    /// `obs_transition_set(transition, source)`, `None` for NULL.
    fn set(&self, transition: Self::Source, source: Option<Self::Source>);
    /// `obs_transition_start(transition, OBS_TRANSITION_MODE_AUTO,
    /// duration_ms, dest)`, `None` for NULL; its result is ignored.
    fn start(&self, transition: Self::Source, duration_ms: u32, dest: Option<Self::Source>);
}

/// The duration of a transition whose item duration is 0, in ms.
pub const DEFAULT_DURATION_MS: u32 = 300;

/// `stop_item_transition(transition)`: a running transition is
/// force-stopped, then cleared.
fn stop_item_transition<T: Transition>(item: &T, transition: T::Source) {
    if !item.running(transition) {
        return;
    }
    item.force_stop(transition);
    item.clear(transition);
}

/// `obs_sceneitem_do_transition(item, visible)` for a non-NULL item: stops
/// the item's running show and hide transitions, then, when the item has a
/// transition for `visible`, sizes it to the item's source, centers and
/// aspect-scales it, makes it an active child of the item's scene with the
/// `"transition_stop"` handler connected, and starts it: hide from the
/// item's source to nothing, show from nothing to the item's source, for the
/// item's duration (300 ms for 0).
pub fn do_transition<T: Transition>(item: &T, visible: bool) {
    for show in [true, false] {
        let slot = item.slot(show);
        stop_item_transition(item, slot);
        item.release(slot);
    }

    let Some(transition) = item.transition(visible) else {
        return;
    };
    start(item, transition, visible);
    item.release(transition);
}

/// Sizes, places and starts the item's transition for `visible`.
fn start<T: Transition>(item: &T, transition: T::Source, visible: bool) {
    let mut duration = item.duration(visible);

    let cx = item.width(item.source());
    let cy = item.height(item.source());
    item.set_size(transition, cx, cy);
    item.center(transition);
    item.scale_aspect(transition);

    if duration == 0 {
        duration = DEFAULT_DURATION_MS;
    }

    let parent = item.parent();
    item.add_active_child(parent, transition);

    if let Some(handler) = item.signal_handler(transition) {
        item.connect(handler, parent);
    }

    if visible {
        item.set(transition, None);
        item.start(transition, duration, Some(item.source()));
    } else {
        item.set(transition, Some(item.source()));
        item.start(transition, duration, None);
    }
}
