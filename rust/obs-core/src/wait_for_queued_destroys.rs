//! `obs_wait_for_queued_destroys()`, from
//! `libobs/obs-wait-for-queued-destroys.c.h`: the drain of the core's
//! destruction task queue.
//!
//! The C reads `obs->destruction_task_thread` once into `queue`, asks
//! `os_task_queue_inside(queue)` and returns without waiting when the caller
//! already runs on that queue's thread, or it would wait for itself. It then
//! waits with `os_task_queue_wait(queue)` until a wait reports no more work,
//! because a destroy can queue more (a scene releasing its items' sources).
//!
//! [`Host`] is the seam: the core field and the two `os_task_queue_*` calls
//! stay outside this module, one method per step, and this module decides the
//! order and the loop. The caller owns the core, the queue and the threading;
//! [`Host::Queue`] is the handle the field held, passed back to both calls
//! untouched.
//!
//! No intentional differences: the function ends when the caller is inside
//! the queue or when a wait reports that no task ran.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]
// RED: the entry-point body below is `todo!()` until the GREEN commit fills
// it in; GREEN removes this allow and adds `clippy::todo` to the deny list.
#![allow(clippy::todo)]

/// The destruction task queue, as the wait sees it.
pub trait Host {
    /// An `os_task_queue_t *`: `obs->destruction_task_thread`, passed back to
    /// [`Host::inside`] and [`Host::wait`] untouched.
    type Queue: Copy;

    /// `obs->destruction_task_thread`. The original reads it once per call
    /// into `queue` and uses that one handle for the inside check and every
    /// wait.
    fn destruction_queue(&mut self) -> Self::Queue;

    /// `os_task_queue_inside(queue)`: whether the caller already runs on this
    /// queue's thread.
    fn inside(&mut self, queue: Self::Queue) -> bool;

    /// `os_task_queue_wait(queue)`: true when a queued task ran before the
    /// wait marker, false when the queue held none; the loop waits again on
    /// true, since a destroy can queue more.
    fn wait(&mut self, queue: Self::Queue) -> bool;
}

/// `obs_wait_for_queued_destroys()`: drains the core's destruction task queue
/// unless the caller already runs on it.
///
/// The queue is read once; inside true returns without waiting; otherwise the
/// waits continue until one reports no work, since a destroy can queue more.
pub fn wait_for_queued_destroys<H: Host>(_host: &mut H) {
    todo!()
}
