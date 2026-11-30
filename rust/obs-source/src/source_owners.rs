//! The source type owner registry of `libobs/obs-source-owners.c.h` (#6018),
//! the override #5906 added so the source profiler names the script a type
//! came from instead of the module that owns its list entry:
//!
//! - `obs_register_source_owner()`: [`Owners::register`];
//! - `obs_source_get_registered_owner()`: [`Owners::get`];
//! - `obs_source_owners_free()`: [`Owners::clear`];
//! - `obs_source_get_owner_mod_name()`: [`owner_mod_name`], the registered
//!   owner of the source's unversioned type ID, else its module's name.
//!
//! The table is a list of copies in registration order. An owner stays at
//! the same address until it is replaced or the table is cleared, so the
//! C shim can hand out a borrowed pointer after it unlocks, as the C did.

use std::ffi::{CStr, CString};

/// One registration: a type ID and its owner, `None` once cleared.
#[derive(Debug)]
struct Entry {
    id: Box<[u8]>,
    owner: Option<CString>,
}

/// The registrations, in the order their IDs were first registered.
#[derive(Debug, Default)]
pub struct Owners {
    entries: Vec<Entry>,
}

impl Owners {
    /// An empty table.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// `obs_register_source_owner(type_id, owner)`: an empty ID does nothing
    /// (the shim maps NULL to it); an ID already in the table gets a copy of
    /// `owner`, or `None` for NULL, in place of its old owner; a new ID with
    /// an owner is appended with copies of both; a new ID with no owner adds
    /// nothing. IDs compare bytewise, as `strcmp` does.
    #[expect(clippy::todo, reason = "RED: the port lands in the next commit")]
    pub fn register(&mut self, type_id: &[u8], owner: Option<&CStr>) {
        let _ = (type_id, owner, &mut self.entries);
        todo!("obs_register_source_owner")
    }

    /// `obs_source_get_registered_owner(type_id)`: the owner of the first
    /// entry whose ID equals `type_id`, `None` when there is none or it was
    /// cleared.
    #[must_use]
    #[expect(clippy::todo, reason = "RED: the port lands in the next commit")]
    pub fn get(&self, type_id: &[u8]) -> Option<&CStr> {
        let _ = (type_id, &self.entries);
        todo!("obs_source_get_registered_owner")
    }

    /// `obs_source_owners_free()`: drops every registration.
    #[expect(clippy::todo, reason = "RED: the port lands in the next commit")]
    pub fn clear(&mut self) {
        let _ = &mut self.entries;
        todo!("obs_source_owners_free")
    }
}

/// `obs_source_get_owner_mod_name()` for a source whose unversioned type ID
/// is `unversioned_id` (`None` for a NULL ID): the owner `registered` finds
/// for it, else what `module` gives (the `mod_name` of the module that owns
/// the source's context, `None` for a type libobs registers itself). A NULL
/// ID finds no registration, and `module` is asked only when nothing was
/// registered.
#[expect(clippy::todo, reason = "RED: the port lands in the next commit")]
pub fn owner_mod_name<T>(
    unversioned_id: Option<&[u8]>,
    registered: impl FnOnce(&[u8]) -> Option<T>,
    module: impl FnOnce() -> Option<T>,
) -> Option<T> {
    let _ = (unversioned_id, registered, module);
    todo!("obs_source_get_owner_mod_name")
}
