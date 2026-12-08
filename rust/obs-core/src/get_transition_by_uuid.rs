//! Transition lookup by UUID (`obs_get_transition_by_uuid()`).

/// Operations performed by `obs_get_transition_by_uuid()`, in the C order.
pub trait Host {
    /// Borrowed UUID string (may represent NULL).
    type Uuid: Copy;
    /// Opaque non-NULL source handle.
    type Source: Copy;

    /// Look up a source by `uuid` (`obs_get_source_by_uuid(uuid)`), returning a
    /// retained reference if found.
    fn get_source_by_uuid(&mut self, uuid: Self::Uuid) -> Option<Self::Source>;

    /// Return whether `source` has `info.type == OBS_SOURCE_TYPE_TRANSITION`.
    /// Only called for a non-NULL source returned by `get_source_by_uuid()`.
    fn is_transition(&mut self, source: Self::Source) -> bool;

    /// Release a non-NULL `source` (`obs_source_release(source)`).
    /// Only called when `get_source_by_uuid()` returned a non-NULL non-transition source.
    fn release_source(&mut self, source: Self::Source);
}

/// Look up a transition by UUID, retaining one reference on success and
/// releasing any non-transition lookup reference on failure.
pub fn get_transition_by_uuid<H: Host>(host: &mut H, uuid: H::Uuid) -> Option<H::Source> {
    let source = host.get_source_by_uuid(uuid)?;
    if host.is_transition(source) {
        Some(source)
    } else {
        host.release_source(source);
        None
    }
}
