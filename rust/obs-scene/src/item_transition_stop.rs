//! `obs_sceneitem_transition_stop` of `obs-sceneitem-transition-stop.c.h`:
//! the `"transition_stop"` handler that `obs_sceneitem_do_transition()`
//! connects on an item's show or hide transition, with the scene's source as
//! its data.
//!
//! The safe core decides the order of the handler's three libobs calls; C
//! keeps the calldata read, the active-child removal and the disconnect of
//! this same handler behind [`Stop`].

/// The handler's libobs calls, for one signal's calldata.
pub trait Stop {
    /// A source as the handler passes it on; NULL is a value too.
    type Source: Copy;
    /// A source's signal handler.
    type Handler;
    /// `calldata_get_ptr(calldata, "source", &transition)`: the source the
    /// signal names, which is the stopped transition.
    fn transition(&self) -> Self::Source;
    /// `obs_source_remove_active_child(parent, child)`.
    fn remove_active_child(&self, parent: Self::Source, child: Self::Source);
    /// `obs_source_get_signal_handler(source)`; `None` for NULL.
    fn signal_handler(&self, source: Self::Source) -> Option<Self::Handler>;
    /// `signal_handler_disconnect(handler, "transition_stop",
    /// obs_sceneitem_transition_stop, parent)`: this same handler, connected
    /// with this parent.
    fn disconnect(&self, handler: Self::Handler, parent: Self::Source);
}

/// `obs_sceneitem_transition_stop`: the calldata's `"source"` leaves
/// `parent`'s active children, then, only when that source has a signal
/// handler, this handler disconnects itself from it, so it runs once per
/// `obs_sceneitem_do_transition()`.
pub fn transition_stop<S: Stop>(stop: &S, parent: S::Source) {
    let transition = stop.transition();
    stop.remove_active_child(parent, transition);
    if let Some(handler) = stop.signal_handler(transition) {
        stop.disconnect(handler, parent);
    }
}
