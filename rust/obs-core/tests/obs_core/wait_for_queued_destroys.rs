//! Tier 1: the safe core of `libobs/obs-wait-for-queued-destroys.c.h` (#7101).
//!
//! A recording fake [`Host`] logs every C-side step the glue asks for, in
//! order, with the queue handle it was given: the one read of the core's
//! destruction queue, the inside check and each wait. The inside answer and
//! the wait answers are knobs, so the order and the handles are pinned, not
//! just the outcomes.
//!
//! The entry point is `todo!()` in this commit, so every case below fails
//! until GREEN fills it in; that is the RED commit's point. The expectations
//! are the C's: the queue is read once; inside true returns without waiting;
//! inside false waits until a wait answers false (re-waiting on every true,
//! because a destroy can queue more), and every call gets that one handle.

use obs_core::wait_for_queued_destroys::{Host, wait_for_queued_destroys};
use std::collections::VecDeque;

/// The handle the fake queue read hands out: any `usize` works, the C passes
/// the pointer through untouched.
const QUEUE: usize = 0xd000_0001;

/// One C-side step the glue asked for, with the queue handle it was given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    /// `obs->destruction_task_thread`, the one read.
    Queue,
    /// `os_task_queue_inside(queue)`.
    Inside(usize),
    /// `os_task_queue_wait(queue)`.
    Wait(usize),
}

/// A recording fake host: `inside` is the inside check's answer and `waits`
/// the answers the waits give, in order (false once the script runs out).
struct Fake {
    inside: bool,
    waits: VecDeque<bool>,
    calls: Vec<Call>,
}

impl Fake {
    fn new(inside: bool, waits: &[bool]) -> Self {
        Self {
            inside,
            waits: waits.iter().copied().collect(),
            calls: Vec::new(),
        }
    }

    /// How often the destruction queue was read.
    fn queue_reads(&self) -> usize {
        self.calls
            .iter()
            .filter(|call| **call == Call::Queue)
            .count()
    }

    /// The handle each inside check and each wait was given, in order.
    fn handles(&self) -> Vec<usize> {
        self.calls
            .iter()
            .filter_map(|call| match call {
                Call::Inside(queue) | Call::Wait(queue) => Some(*queue),
                Call::Queue => None,
            })
            .collect()
    }
}

impl Host for Fake {
    type Queue = usize;

    fn destruction_queue(&mut self) -> usize {
        self.calls.push(Call::Queue);
        QUEUE
    }

    fn inside(&mut self, queue: usize) -> bool {
        self.calls.push(Call::Inside(queue));
        self.inside
    }

    fn wait(&mut self, queue: usize) -> bool {
        self.calls.push(Call::Wait(queue));
        self.waits.pop_front().unwrap_or(false)
    }
}

#[test]
fn inside_true_returns_without_waiting() {
    let mut fake = Fake::new(true, &[true, false]);
    wait_for_queued_destroys(&mut fake);
    assert_eq!(fake.calls, [Call::Queue, Call::Inside(QUEUE)]);
    assert_eq!(fake.queue_reads(), 1);
    assert_eq!(fake.waits.len(), 2, "no wait is made while inside");
}

#[test]
fn inside_false_waits_until_a_wait_returns_false() {
    let mut fake = Fake::new(false, &[true, true, false, true]);
    wait_for_queued_destroys(&mut fake);
    assert_eq!(
        fake.calls,
        [
            Call::Queue,
            Call::Inside(QUEUE),
            Call::Wait(QUEUE),
            Call::Wait(QUEUE),
            Call::Wait(QUEUE),
        ]
    );
    assert_eq!(fake.queue_reads(), 1);
    assert_eq!(fake.waits.len(), 1, "the wait after false is not made");
}

#[test]
fn inside_false_first_wait_false_waits_once() {
    let mut fake = Fake::new(false, &[false, true, true]);
    wait_for_queued_destroys(&mut fake);
    assert_eq!(
        fake.calls,
        [Call::Queue, Call::Inside(QUEUE), Call::Wait(QUEUE)]
    );
    assert_eq!(fake.queue_reads(), 1);
    assert_eq!(fake.waits.len(), 2, "nothing waits after the first false");
}

#[test]
fn the_queue_handle_passed_on_is_the_one_read() {
    let mut fake = Fake::new(false, &[true, true, true, false]);
    wait_for_queued_destroys(&mut fake);
    assert_eq!(
        fake.handles(),
        [QUEUE, QUEUE, QUEUE, QUEUE, QUEUE],
        "inside and every wait receive the handle the read returned"
    );
    assert_eq!(fake.queue_reads(), 1, "the queue is read exactly once");
    assert_eq!(
        fake.calls,
        [
            Call::Queue,
            Call::Inside(QUEUE),
            Call::Wait(QUEUE),
            Call::Wait(QUEUE),
            Call::Wait(QUEUE),
            Call::Wait(QUEUE),
        ]
    );
}

#[test]
fn a_long_run_waits_until_false() {
    let mut script = vec![true; 8];
    script.push(false);
    let mut fake = Fake::new(false, &script);
    wait_for_queued_destroys(&mut fake);
    let mut expected = vec![Call::Queue, Call::Inside(QUEUE)];
    expected.extend([Call::Wait(QUEUE); 9]);
    assert_eq!(fake.calls, expected);
    assert_eq!(fake.queue_reads(), 1);
    assert!(fake.waits.is_empty());
}
