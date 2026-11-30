//! The versioned source type lookup and the type enable switch of
//! `libobs/obs-source-info-versioned.c.h`:
//!
//! - `get_source_info2()`: the first registered source type whose
//!   unversioned ID equals the asked one, bytewise like `strcmp`, and whose
//!   version equals the asked version. `obs_register_source_s()` uses it to
//!   refuse a duplicate registration.
//! - `obs_enable_source_type()`: clear or set `OBS_SOURCE_CAP_DISABLED` in a
//!   type's output flags, every other flag kept.
//!
//! The registry is read through [`VersionedRegistry`] and a type's flags
//! through [`TypeFlags`], so the core never sees `struct obs_source_info`:
//! the C shim answers with the core's `source_types` array and returns the
//! C entry's own address.
//!
//! One intentional difference from the C, the same as `get_source_info()`'s
//! (#4608): a NULL asked ID finds nothing. The C passes it to `strcmp`,
//! which crashes once any type is registered. A registered NULL unversioned
//! ID matches nothing.

/// `OBS_SOURCE_CAP_DISABLED` (`obs-source.h`): the type is hidden from the
/// lists of types a user can add.
pub const CAP_DISABLED: u32 = 1 << 10;

/// The core's list of registered source types, as the versioned lookup
/// reads it.
pub trait VersionedRegistry {
    /// How many types are registered (`source_types.num`). Read again
    /// before each entry, as the C loop condition does.
    fn count(&mut self) -> usize;
    /// The unversioned ID of entry `index`
    /// (`source_types.array[index].unversioned_id`), or `None` for a NULL
    /// ID, which no asked ID matches.
    fn unversioned_id(&mut self, index: usize) -> Option<&[u8]>;
    /// The version of entry `index` (`source_types.array[index].version`).
    /// Read only for an entry whose unversioned ID matched, as the C's `&&`
    /// does.
    fn version(&mut self, index: usize) -> u32;
}

/// The index of the first entry whose unversioned ID is `unversioned_id`
/// and whose version is `version`, or `None`. A NULL `unversioned_id`
/// (`None`) finds nothing and reads nothing. The asked ID is read
/// (`unversioned_id` is called) only where the C compares it: once, at the
/// first entry, so with nothing registered it is never read.
pub fn find<'a, R: VersionedRegistry + ?Sized>(
    registry: &mut R,
    unversioned_id: Option<impl FnOnce() -> &'a [u8]>,
    version: u32,
) -> Option<usize> {
    let mut read = Some(unversioned_id?);
    let mut asked = None;
    let mut index = 0;
    while index < registry.count() {
        let id: &[u8] = asked.get_or_insert_with(|| read.take().map_or(&[][..], |read| read()));
        if registry.unversioned_id(index) == Some(id) && registry.version(index) == version {
            return Some(index);
        }
        index += 1;
    }
    None
}

/// The output flags of one registered source type.
pub trait TypeFlags {
    /// `info->output_flags`.
    fn output_flags(&mut self) -> u32;
    /// Store `info->output_flags`.
    fn set_output_flags(&mut self, flags: u32);
}

/// `obs_enable_source_type()` once the type is found: read its flags once,
/// then store them with [`CAP_DISABLED`] cleared (`enable`) or set.
pub fn set_enabled<T: TypeFlags + ?Sized>(info: &mut T, enable: bool) {
    let flags = info.output_flags();
    info.set_output_flags(if enable {
        flags & !CAP_DISABLED
    } else {
        flags | CAP_DISABLED
    });
}
