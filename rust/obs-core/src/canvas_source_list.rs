//! Canvas source-list membership (`obs_canvas_insert_source` and
//! `obs_canvas_remove_source`, #6604). C keeps the source and canvas layouts,
//! the references, the canvas name table, the signals and the scene
//! enumerations; this decides what runs and in which order.
//!
//! Intentional differences from the C, all for a source and a canvas that two
//! threads take apart at the same time:
//!
//! - the source's weak canvas reference is dropped after the pointer to it is
//!   cleared, not before, and readers take their own (#7743);
//! - only the call that takes the source out of the name table signals, drops
//!   the canvas's reference and removes a group's items. The C did all three
//!   for a source that was not in the table, too (#7742);
//! - a source leaves the list of a canvas whose last strong reference is gone.
//!   The C left it there, to be read after it was freed (#7744);
//! - a group is taken out of the canvas's scenes after the canvas's lock is
//!   released, on references taken under it. The C locks each scene inside the
//!   canvas's lock, while code that runs with a scene locked takes them the
//!   other way round (#7980).

/// Which canvas signal a membership change sends (`canvas_dosignal_source`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    /// `source_add`, after the source joined the canvas name table.
    Add,
    /// `source_remove`, after it left it.
    Remove,
}

/// What [`Host::leave_dying`] found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    /// The source is not in the canvas's list (any more).
    NotListed,
    /// Another thread is using the list; ask again.
    Busy,
    /// The source left the list; `held` when the canvas had a reference on it,
    /// which is now the caller's to release.
    Done { held: bool },
}

/// Operations on the source, its canvas and the canvas's scenes.
pub trait Host {
    /// A canvas pointer: the caller's, or a strong reference from a weak one.
    type Canvas: Copy;
    /// A weak canvas reference of the caller's own, or NULL.
    type Weak: Copy;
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
    /// A weak reference on the source's canvas, for the caller to release.
    fn weak(&mut self, source: Self::Source) -> Self::Weak;
    /// The canvas behind the weak reference, if it is still alive.
    fn canvas(&mut self, weak: Self::Weak) -> Option<Self::Canvas>;
    /// Drop the reference [`Host::weak`] took.
    fn release_weak(&mut self, weak: Self::Weak);
    /// Take the source out of the canvas's name table: `false` if another
    /// thread already did.
    fn remove_name(&mut self, canvas: Self::Canvas, source: Self::Source) -> bool;
    /// Take the source out of the list of a canvas that has no strong
    /// reference left, if it is still there.
    fn leave_dying(&mut self, source: Self::Source, weak: Self::Weak) -> Leave;
    /// Let another thread finish with the list.
    fn wait(&mut self);
    /// Whether the source's wait mutex is the canvas's source mutex.
    fn uses_canvas_mutex(&self, source: Self::Source, canvas: Self::Canvas) -> bool;
    /// Point the source's wait mutex back at the global source mutex.
    fn restore_mutex(&mut self, source: Self::Source);
    fn release_source(&mut self, source: Self::Source);
    fn is_group(&mut self, source: Self::Source) -> bool;
    /// `obs_canvas_enum_scenes`: visit each scene source of the canvas, with
    /// the canvas's source mutex held. A visit must not lock a scene.
    fn enum_scenes<F: FnMut(&mut Self, Self::Source)>(&mut self, canvas: Self::Canvas, visit: F);
    /// `obs_scene_from_source`.
    fn scene(&mut self, source: Self::Source) -> Self::Scene;
    /// `obs_scene_enum_items`: visit each item of the scene.
    fn enum_items<F: FnMut(&mut Self, Self::Item)>(&mut self, scene: Self::Scene, visit: F);
    fn item_source(&self, item: Self::Item) -> Self::Source;
    fn remove_item(&mut self, item: Self::Item);
    fn release_canvas(&mut self, canvas: Self::Canvas);
    /// Clear the source's canvas pointer if it is still `weak`, then drop the
    /// source's own weak reference.
    fn clear(&mut self, source: Self::Source, weak: Self::Weak);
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
    let weak = host.weak(source);
    if let Some(canvas) = host.canvas(weak) {
        if host.remove_name(canvas, source) {
            leave(host, canvas, source);
        }
        host.release_canvas(canvas);
    } else if leave_dying(host, source, weak) {
        host.release_source(source);
    }
    host.clear(source, weak);
    host.release_weak(weak);
}

/// The canvas's destroy has begun but may not have reached its list yet.
/// Returns whether the canvas's reference on the source is now the caller's.
fn leave_dying<H: Host>(host: &mut H, source: H::Source, weak: H::Weak) -> bool {
    loop {
        match host.leave_dying(source, weak) {
            Leave::NotListed => return false,
            Leave::Done { held } => return held,
            Leave::Busy => host.wait(),
        }
    }
}

/// What follows once the source is out of a live canvas's name table.
fn leave<H: Host>(host: &mut H, canvas: H::Canvas, source: H::Source) {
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
    if host.is_group(source) {
        leave_scenes(host, canvas, source);
    }
}

/// Take a group that left the canvas out of every scene of the canvas. The
/// scenes are listed under the canvas's source mutex and walked after it: a
/// scene's lock comes before the canvas's, never inside it (#7980).
///
/// A scene that moves to another canvas between the two steps is still walked.
/// One that joins this canvas after the first step is not, as when it joined
/// after the C's walk. A removed group cannot be in such a scene: it is marked
/// removed before it leaves the canvas, and `obs_scene_add()` refuses it. An
/// add that passed that check just before may still link the item after its
/// scene was walked, here as in the C; the scene's next transform update or
/// `obs_scene_prune_sources()` removes it.
fn leave_scenes<H: Host>(host: &mut H, canvas: H::Canvas, group: H::Source) {
    let mut scenes = Vec::new();
    host.enum_scenes(canvas, |host, scene_source| {
        host.get_ref(scene_source);
        scenes.push(scene_source);
    });
    for scene_source in scenes {
        let scene = host.scene(scene_source);
        host.enum_items(scene, |host, item| {
            if host.item_source(item) == group {
                host.remove_item(item);
            }
        });
        host.release_source(scene_source);
    }
}

/// The canvas holds scenes and the source is one (`is_scene` asked only then).
fn holds_scene<H: Host>(host: &mut H, canvas: H::Canvas, source: H::Source) -> bool {
    crate::canvas_rules::holds_scenes(host.flags(canvas)) && host.is_scene(source)
}
