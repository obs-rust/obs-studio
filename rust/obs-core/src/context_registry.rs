//! The core's object registries (#7702): the outputs, the encoders and the
//! services that exist, in creation order, with an index by name.
//!
//! One [`Registry`] replaces the intrusive list of one type
//! (`obs->data.first_output`, `first_encoder`, `first_service`). It stores
//! handles and never looks through one. An object is in it from its creation
//! until its destroy takes it out, so a listed object may already have lost
//! its last reference: whoever hands one out must first get a strong reference
//! ([`crate::ffi::context_registry`] does).
//!
//! The names are a second copy of `context.name`, as the hash of a uthash
//! table is. Insert and [`Registry::rename`] are the only ways to change them,
//! under the lock of the registry. Two objects may have the same name: C never
//! made these names unique.

#![allow(dead_code, clippy::todo)]

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::Hash;
use std::sync::Arc;

/// Creation order: a higher number is a newer object.
type Order = u64;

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

impl<H: Copy + Eq + Hash> Registry<H> {
    pub fn insert(&mut self, _handle: H, _name: Option<&[u8]>) -> Option<H> {
        todo!("#7702")
    }
    pub fn remove(&mut self, _handle: H) -> Option<Neighbours<H>> {
        todo!("#7702")
    }
    pub fn rename(&mut self, _handle: H, _name: Option<&[u8]>) -> bool {
        todo!("#7702")
    }
    pub fn newest(&self) -> Option<H> {
        todo!("#7702")
    }
    pub fn older_than(&self, _handle: H) -> Option<H> {
        todo!("#7702")
    }
    pub fn iter(&self) -> impl Iterator<Item = H> + '_ {
        std::iter::from_fn(|| todo!("#7702"))
    }
    pub fn named(&self, _name: &[u8]) -> impl Iterator<Item = H> + '_ {
        std::iter::from_fn(|| todo!("#7702"))
    }
    pub fn len(&self) -> usize {
        todo!("#7702")
    }
    pub fn is_empty(&self) -> bool {
        todo!("#7702")
    }
}
