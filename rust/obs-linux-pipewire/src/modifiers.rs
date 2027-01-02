//! The DMA-BUF modifiers a PipeWire video stream offers for each format
//! (`pipewire.c.h`): whether the GPU imports a DRM format at all, and the
//! modifiers a format keeps after the import of a frame failed.
//!
//! The modifier of a frame comes from the server, another process: any value
//! is possible. The lists themselves, the graphics queries and the
//! renegotiation stay C.

use crate::video_view::{Version, version_at_least};

/// `DRM_FORMAT_MOD_INVALID` (`drm_fourcc.h`): the buffer's layout is
/// implicit, chosen by the driver.
pub const MOD_INVALID: u64 = 0x00ff_ffff_ffff_ffff;

/// Whether `format`, a DRM fourcc, is one of the `formats` the GPU imports.
#[must_use]
pub fn drm_format_available(format: u32, formats: &[u32]) -> bool {
    formats.contains(&format)
}

/// After the import of a frame with `modifier` failed: moves the modifiers
/// the format still offers to the front of `modifiers`, in their order, and
/// returns how many they are.
///
/// A server of 0.3.40 or newer renegotiates with the list less `modifier`.
/// Modifier negotiation needs 0.3.40, so with an older server the format
/// keeps none ("On failed import drop all modifiers", commit 13693bd199) and
/// the next negotiation offers it without modifiers.
pub fn remove(modifiers: &mut [u64], modifier: u64, server: &Version) -> usize {
    if !version_at_least(server, 0, 3, 40) {
        return 0;
    }
    let mut kept = 0;
    for i in 0..modifiers.len() {
        if modifiers[i] != modifier {
            modifiers[kept] = modifiers[i];
            kept += 1;
        }
    }
    kept
}
