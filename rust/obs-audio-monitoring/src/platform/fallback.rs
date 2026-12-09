//! Portable fallback when OS virtual-memory mirroring is unavailable.

/// Uninhabited placeholder mapping on targets without mirrored VM support.
pub(crate) struct MirroredMapping {
    _private: (),
}

impl MirroredMapping {
    pub(crate) fn new(_min_frames: usize) -> Option<Self> {
        None
    }

    #[inline]
    pub(crate) const fn len_frames(&self) -> usize {
        0
    }

    #[inline]
    pub(crate) const fn is_pinned(&self) -> bool {
        false
    }

    /// # Safety
    /// Never called because `MirroredMapping::new` always returns `None`.
    #[inline]
    pub(crate) unsafe fn slice_at(&self, _start_frame: usize, _len: usize) -> &[f32] {
        &[]
    }

    /// # Safety
    /// Never called because `MirroredMapping::new` always returns `None`.
    #[inline]
    #[allow(clippy::mut_from_ref)]
    pub(crate) unsafe fn slice_mut_at(&self, _start_frame: usize, _len: usize) -> &mut [f32] {
        &mut []
    }
}
