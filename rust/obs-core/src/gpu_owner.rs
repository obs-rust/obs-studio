//! Safe core of `libobs/obs-gpu-owner.c.h`: the source profiler's GPU
//! memory owner (#6470).
//!
//! - [`push`] / [`pop`]: the thread's owner, set around every source
//!   callback that can make GPU objects. Push stores the new owner and
//!   hands back the previous one; pop puts it back, so nested callbacks (a
//!   filter rendering its target) credit the inner source.
//! - [`created`]: the GPU memory hook's `created`. A resource made while
//!   the thread has an owner is filed under that owner with its name and
//!   plugin; otherwise under libobs itself.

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

use core::cell::Cell;

/// `obs_gpu_owner_push()`: store `source` as the owner and return the
/// previous one.
pub fn push<S: Copy>(owner: &Cell<S>, source: S) -> S {
    owner.replace(source)
}

/// `obs_gpu_owner_pop()`: restore `previous`.
pub fn pop<S: Copy>(owner: &Cell<S>, previous: S) {
    owner.set(previous);
}

/// Where `created` files a resource.
pub trait Table {
    /// A source.
    type Source: Copy;
    /// A GPU resource.
    type Resource: Copy;
    /// `source_profiler_gpu_create(resource, owner, owner's name, owner's
    /// plugin, bytes)`.
    fn create_owned(&mut self, resource: Self::Resource, owner: Self::Source, bytes: u64);
    /// `source_profiler_gpu_create(resource, NULL, NULL, NULL, bytes)`.
    fn create_core(&mut self, resource: Self::Resource, bytes: u64);
}

/// `gpu_memory_created()`: file `resource` under `owner`, or under libobs
/// with none.
pub fn created<T: Table>(
    table: &mut T,
    owner: Option<T::Source>,
    resource: T::Resource,
    bytes: u64,
) {
    match owner {
        Some(owner) => table.create_owned(resource, owner, bytes),
        None => table.create_core(resource, bytes),
    }
}
