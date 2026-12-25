//! Canvas rename orchestration. C retains the opaque canvas and context layouts.
//! Names are bytes; removed canvases deliberately remain renameable.

/// Operations on a live canvas and the requested name, captured by the host.
pub trait Host {
    /// The old and the new name of this rename.
    type Names;
    /// Signal payload, retained until both notifications have returned.
    type Data;
    fn requested(&self) -> Option<&[u8]>;
    fn flags(&self) -> u32;
    fn current(&self) -> &[u8];
    fn private(&self) -> bool;
    /// The context setter with no table. Both names come from the rename
    /// itself: read before or after it, the canvas's name can be another
    /// thread's (#7768).
    fn rename_private(&mut self) -> Self::Names;
    /// The context setter on the table of named canvases, with the names as
    /// above.
    fn rename_public(&mut self) -> Self::Names;
    fn data(&mut self, names: Self::Names) -> Self::Data;
    fn signal_local(&mut self, data: &mut Self::Data);
    fn signal_global(&mut self, data: &mut Self::Data);
    fn free_data(&mut self, data: Self::Data);
}

/// Run the original setter's short circuits, update, notifications and cleanup.
pub fn set_name(host: &mut impl Host) {
    if crate::canvas_rules::name_empty(host.requested().and_then(|name| name.first().copied())) {
        return;
    }
    if !crate::canvas_rules::renames(host.flags()) {
        return;
    }
    if host.requested() == Some(host.current()) {
        return;
    }
    let names = if host.private() {
        host.rename_private()
    } else {
        host.rename_public()
    };
    let mut data = host.data(names);
    host.signal_local(&mut data);
    // Re-read after callbacks: the C setter does not snapshot private state.
    if !host.private() {
        host.signal_global(&mut data);
    }
    host.free_data(data);
}
