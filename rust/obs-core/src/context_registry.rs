//! The core's object registries (#7702): the outputs, the encoders, the
//! services, the sources and the canvases that exist, in creation order, with an index by
//! name.
//!
//! One [`Registry`] replaces the intrusive list of one type
//! (`obs->data.first_output`, `first_encoder`, `first_service`) or one hash
//! table of sources or canvases (`obs->data.sources` and `canvases`, whose names
//! are UUIDs, `public_sources` and `named_canvases`). It stores handles and never looks through one. An object is in it from its creation
//! until its destroy takes it out, so a listed object may already have lost
//! its last reference: whoever hands one out must first get a strong reference
//! ([`crate::ffi::context_registry`] does).
//!
//! The names are a second copy of `context.name`, as the hash of a uthash
//! table is. Insert and [`Registry::rename`] are the only ways to change them,
//! under the lock of the registry. Two objects may have the same name: C never
//! made the names of the listed types unique. Those of sources are, by the
//! code that inserts them.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::Hash;
use std::sync::Arc;

/// Creation order: a higher number is a newer object.
type Order = u64;

/// A place in the creation order, for a walk from the oldest object that lets
/// go of the registry at every step. It names no object, so it stays usable
/// when the object at it, or the next one, is taken out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place(Order);

impl Place {
    /// Just after this place.
    pub fn past(self) -> Self {
        Self(self.0.saturating_add(1))
    }

    /// The place as a number, for a walk that C drives. 0 is the start.
    pub fn order(self) -> u64 {
        self.0
    }

    pub fn from_order(order: u64) -> Self {
        Self(order)
    }
}

struct Entry<H> {
    handle: H,
    /// The key in [`Registry::names`]. `None`: not found by name.
    name: Option<Arc<[u8]>>,
}

/// The objects on both sides of a place in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Neighbours<H> {
    pub newer: Option<H>,
    pub older: Option<H>,
}

/// The objects of one type.
pub struct Registry<H> {
    next: Order,
    entries: BTreeMap<Order, Entry<H>>,
    orders: HashMap<H, Order>,
    names: HashMap<Arc<[u8]>, BTreeSet<Order>>,
}

impl<H> Default for Registry<H> {
    fn default() -> Self {
        Self {
            next: 0,
            entries: BTreeMap::new(),
            orders: HashMap::new(),
            names: HashMap::new(),
        }
    }
}

impl<H> Registry<H> {
    /// An empty registry whose first object comes at `place`. A registry that
    /// follows another one starts at its [`Registry::end`], so that a walk
    /// which goes on from the old one finds the new objects.
    pub fn starting_at(place: Place) -> Self {
        Self {
            next: place.0,
            ..Self::default()
        }
    }

    /// After every object that has been listed.
    pub fn end(&self) -> Place {
        Place(self.next)
    }
}

impl<H: Copy + Eq + Hash> Registry<H> {
    /// Add `handle` as the newest object. `name` is `None` for an object that
    /// a lookup must not find (a private one). Returns the object that was the
    /// newest until now. A handle that is already listed stays where it is.
    pub fn insert(&mut self, handle: H, name: Option<&[u8]>) -> Option<H> {
        let older = self.newest();
        if self.orders.contains_key(&handle) {
            return older;
        }
        let order = self.next;
        self.next = self.next.saturating_add(1);
        self.orders.insert(handle, order);
        self.entries.insert(order, Entry { handle, name: None });
        self.set_name(order, name);
        older
    }

    /// Take `handle` out: the objects that were next to it, or `None` when it
    /// is not listed.
    pub fn remove(&mut self, handle: H) -> Option<Neighbours<H>> {
        let order = self.orders.remove(&handle)?;
        self.set_name(order, None);
        self.entries.remove(&order);
        Some(Neighbours {
            newer: self.entries.range(order..).next().map(|(_, e)| e.handle),
            older: self.before(order),
        })
    }

    /// Change the name that finds `handle`. Its place in the order stays.
    /// False when it is not listed.
    pub fn rename(&mut self, handle: H, name: Option<&[u8]>) -> bool {
        let Some(&order) = self.orders.get(&handle) else {
            return false;
        };
        self.set_name(order, name);
        true
    }

    fn set_name(&mut self, order: Order, name: Option<&[u8]>) {
        let Some(entry) = self.entries.get_mut(&order) else {
            return;
        };
        let name: Option<Arc<[u8]>> = name.map(Arc::from);
        let old = std::mem::replace(&mut entry.name, name.clone());
        if let Some(old) = old
            && let Some(orders) = self.names.get_mut(&old)
        {
            orders.remove(&order);
            if orders.is_empty() {
                self.names.remove(&old);
            }
        }
        if let Some(name) = name {
            self.names.entry(name).or_default().insert(order);
        }
    }

    fn before(&self, order: Order) -> Option<H> {
        self.entries
            .range(..order)
            .next_back()
            .map(|(_, entry)| entry.handle)
    }

    /// The head of the C list.
    pub fn newest(&self) -> Option<H> {
        self.entries.values().next_back().map(|entry| entry.handle)
    }

    /// The object after `handle` in the C list; `None` when `handle` is the
    /// oldest one or is not listed.
    pub fn older_than(&self, handle: H) -> Option<H> {
        self.before(*self.orders.get(&handle)?)
    }

    /// Every object, newest first.
    pub fn iter(&self) -> impl Iterator<Item = H> + '_ {
        self.entries.values().rev().map(|entry| entry.handle)
    }

    /// The oldest object at `place` or after it, and its own place.
    pub fn at(&self, place: Place) -> Option<(Place, H)> {
        self.entries
            .range(place.0..)
            .next()
            .map(|(&order, entry)| (Place(order), entry.handle))
    }

    pub fn contains(&self, handle: H) -> bool {
        self.orders.contains_key(&handle)
    }

    /// The objects called exactly `name`, newest first.
    pub fn named(&self, name: &[u8]) -> impl Iterator<Item = H> + '_ {
        self.names
            .get(name)
            .into_iter()
            .flat_map(|orders| orders.iter().rev())
            .filter_map(|order| self.entries.get(order))
            .map(|entry| entry.handle)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}
