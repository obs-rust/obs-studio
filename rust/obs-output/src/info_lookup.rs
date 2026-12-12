//! The encoder and output type lookups of `libobs/obs-encoder-info-lookup.c.h`
//! and `libobs/obs-output-info-lookup.c.h`, `find_encoder()` and
//! `find_output()`: the first registered type whose ID equals the asked ID,
//! bytewise like `strcmp`, in registration order.
//!
//! The registry is read through [`Registry`], so the core never sees
//! `struct obs_encoder_info` or `struct obs_output_info`: the C shims answer
//! with the core's `encoder_types` or `output_types` array and return the C
//! entry's own address.
//!
//! Two intentional differences from the C: a NULL asked ID finds nothing
//! (`find_output()` already returned NULL for it; `find_encoder()` passed it
//! to `strcmp`, which crashes once any encoder type is registered), and a
//! registered NULL ID matches nothing (both passed it to `strcmp`).

/// The core's list of registered encoder or output types, as the lookup
/// reads it.
pub trait Registry {
    /// How many types are registered (`encoder_types.num` or
    /// `output_types.num`). Read again before each entry, as the C loop
    /// condition does.
    fn count(&mut self) -> usize;
    /// The ID of entry `index`, or `None` for a NULL ID, which no asked ID
    /// matches.
    fn id(&mut self, index: usize) -> Option<&[u8]>;
}

/// The index of the first entry whose ID is `id`, or `None`. A NULL `id`
/// (`None`) finds nothing and reads nothing. The asked ID is read (`id` is
/// called) only where the C compares it: once, at the first entry, so with
/// nothing registered it is never read.
pub fn find<'a, R: Registry + ?Sized>(
    registry: &mut R,
    id: Option<impl FnOnce() -> &'a [u8]>,
) -> Option<usize> {
    let mut read = Some(id?);
    let mut asked = None;
    let mut index = 0;
    while index < registry.count() {
        let id: &[u8] = asked.get_or_insert_with(|| read.take().map_or(&[][..], |read| read()));
        if registry.id(index) == Some(id) {
            return Some(index);
        }
        index += 1;
    }
    None
}
