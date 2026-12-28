//! `obs_enum_outputs()`, `obs_enum_encoders()` and `obs_enum_services()`
//! (`libobs/obs-enum-contexts.c.h`, #5450): the walk over a snapshot of strong
//! references.
//!
//! The callback may release the caller's own reference to the object it gets,
//! create objects and enumerate again. The snapshot keeps every object alive
//! until the walk is over. Its references are given back after that, without
//! the lock of the registry, because the last one destroys the object.

/// Visit `snapshot` in order until `visit` answers false, then drop it.
pub fn walk<R>(snapshot: Vec<R>, visit: impl FnMut(&R) -> bool) {
    let _ = snapshot.iter().all(visit);
}
