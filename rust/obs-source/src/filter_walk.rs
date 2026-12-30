//! The calls into a source's filters that run without its `filter_mutex`
//! (#7921): which of them are in progress, and the filters that left the
//! list meanwhile.
//!
//! The list owns a reference to each filter. A filter that leaves the list
//! during a walk keeps that reference here ([`Walks::release`]) until the
//! last walk ends ([`Walks::end`]), so every filter that is in the list at
//! any time during a walk outlives it.
//!
//! The caller keeps one [`Walks`] per source, changes it only under
//! `filter_mutex`, and releases what it gets back without the lock.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

/// The walks over one source's filters. `F` is the list's reference to a
/// filter.
#[derive(Debug)]
pub struct Walks<F> {
    active: usize,
    changes: usize,
    parked: Vec<F>,
}

/// Where the list was when a walk began.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Begun(usize);

/// What the end of a walk found.
#[derive(Debug, PartialEq, Eq)]
#[must_use = "the parked references are the caller's to release"]
pub struct Ended<F> {
    /// Whether a filter left the list since the walk began.
    pub changed: bool,
    /// The references no walk needs any more, in the order the filters left.
    pub parked: Vec<F>,
}

impl<F> Default for Walks<F> {
    fn default() -> Self {
        Self {
            active: 0,
            changes: 0,
            parked: Vec::new(),
        }
    }
}

impl<F> Walks<F> {
    /// A walk begins.
    pub fn begin(&mut self) -> Begun {
        self.active = self.active.saturating_add(1);
        Begun(self.changes)
    }

    /// A filter left the list, or the whole list was replaced.
    pub fn left(&mut self) {
        self.changes = self.changes.wrapping_add(1);
    }

    /// The reference of a filter that has left the list: given back when no
    /// walk is in progress, else kept until the last one ends.
    pub fn release(&mut self, filter: F) -> Option<F> {
        if self.active == 0 {
            return Some(filter);
        }
        self.parked.push(filter);
        None
    }

    /// The walk that `begun` came from ends.
    pub fn end(&mut self, begun: Begun) -> Ended<F> {
        self.active = self.active.saturating_sub(1);
        Ended {
            changed: self.changes != begun.0,
            parked: if self.active == 0 {
                std::mem::take(&mut self.parked)
            } else {
                Vec::new()
            },
        }
    }
}
