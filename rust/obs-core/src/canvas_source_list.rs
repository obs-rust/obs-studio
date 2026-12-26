//! Canvas source-list membership (`obs_canvas_insert_source` and
//! `obs_canvas_remove_source`, #6604). C keeps the source and canvas layouts,
//! the references, the signals and the scene enumerations, and
//! [`crate::ffi::canvas_sources`] the list (#7702); this decides what runs and in
//! which order.
//!
//! Intentional differences from the C, for a source and a canvas that two
//! threads take apart at the same time, or that a callback gives up:
//!
//! - the source's weak canvas reference is dropped after the pointer to it is
//!   cleared, not before, and readers take their own (#7743);
//! - only the call that takes the source out of the list signals, drops
//!   the canvas's reference and removes a group's items. The C did all three
//!   for a source that was not in it, too (#7742);
//! - a source leaves the list of a canvas whose last strong reference is gone.
//!   The C left it there, to be read after it was freed (#7744);
//! - a group is taken out of the canvas's scenes after the canvas's lock is
//!   released, on references taken under it. The C locks each scene inside the
//!   canvas's lock, while code that runs with a scene locked takes them the
//!   other way round (#7980);
//! - an insert holds a reference on the canvas until it is done. In the C the log
//!   handler of the duplicate-name warning, or a `source_add` handler, could
//!   give up the last one, and the insert went on with a freed canvas (#7702);
//! - `context.mutex` of a source is never the canvas's mutex. Whoever leaves the
//!   list, or walks it, takes that one itself, so no deferred destroy waits on
//!   it, and nothing dangles when the canvas is freed (#2547).

/// Which canvas signal a membership change sends (`canvas_dosignal_source`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    /// `source_add`, after the source joined the canvas's list.
    Add,
    /// `source_remove`, after it left it.
    Remove,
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
    /// A reference on the canvas for the time of an insert; `None` when it is
    /// being destroyed, which its `canvas_destroy` handlers may still insert in.
    fn hold_canvas(&mut self, canvas: Self::Canvas) -> Option<Self::Canvas>;
    /// List the source as the canvas's newest one. The warning about a name that
    /// is taken comes after the list is unlocked.
    fn list(&mut self, canvas: Self::Canvas, source: Self::Source);
    fn signal(&mut self, signal: Signal, canvas: Self::Canvas, source: Self::Source);
    /// A weak reference on the source's canvas, for the caller to release.
    fn weak(&mut self, source: Self::Source) -> Self::Weak;
    /// The canvas behind the weak reference, if it is still alive.
    fn canvas(&mut self, weak: Self::Weak) -> Option<Self::Canvas>;
    /// Drop the reference [`Host::weak`] took.
    fn release_weak(&mut self, weak: Self::Weak);
    /// Take the source out of the canvas's list: `false` if another thread
    /// already did. A private scene may know its canvas without being in the
    /// list; it is removed like a listed one, as in the C.
    fn unlist(&mut self, canvas: Self::Canvas, source: Self::Source) -> bool;
    /// Take the source out of the list of a canvas that has no strong
    /// reference left, if it is still there. True when the canvas had a
    /// reference on the source, which is now the caller's to release.
    fn leave_dying(&mut self, source: Self::Source, weak: Self::Weak) -> bool;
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
/// it out of its previous canvas, then the weak reference, the list and
/// `source_add`.
pub fn insert_source<H: Host>(host: &mut H, canvas: H::Canvas, source: H::Source) {
    let held = host.hold_canvas(canvas);
    if holds_scene(host, canvas, source) {
        host.get_ref(source);
    }
    if host.has_canvas(source) {
        remove_source(host, source);
    }
    host.set_weak(source, canvas);
    host.list(canvas, source);
    host.signal(Signal::Add, canvas, source);
    if let Some(held) = held {
        host.release_canvas(held);
    }
}

/// Take `source` out of its canvas. The weak reference is released even when
/// the canvas is gone (#2038), and the source's canvas pointer always cleared.
pub fn remove_source<H: Host>(host: &mut H, source: H::Source) {
    let weak = host.weak(source);
    if let Some(canvas) = host.canvas(weak) {
        if host.unlist(canvas, source) {
            leave(host, canvas, source);
        }
        host.release_canvas(canvas);
    } else if host.leave_dying(source, weak) {
        // The canvas's destroy has begun but had not reached its list yet.
        host.release_source(source);
    }
    host.clear(source, weak);
    host.release_weak(weak);
}

/// What follows once the source is out of a live canvas's list.
fn leave<H: Host>(host: &mut H, canvas: H::Canvas, source: H::Source) {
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
