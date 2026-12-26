//! Canvas source rename orchestration (`obs_canvas_rename_source`, #6593).
//! C keeps the source and canvas layouts, the canvas name table and the
//! signal handlers; this decides what runs and in which order.

/// Operations on the source being renamed, its canvas and the core handler.
pub trait Host {
    /// A strong reference to the source's canvas.
    type Canvas: Copy;
    /// The old and the new name of this rename.
    type Names;
    /// The signal payload, shared by every notification.
    type Data;
    /// The canvas behind the source's weak reference, if it is still alive.
    fn canvas(&mut self) -> Option<Self::Canvas>;
    /// Rename the source's context in the canvas name table: `None`, with
    /// nothing changed, when the source is not in it. Both names come from
    /// the rename itself: read before or after it, the source's name can be
    /// another thread's (#7748). The source keeps its place in the canvas's
    /// list; the C made it the newest (#7702).
    fn rename(&mut self, canvas: Self::Canvas) -> Option<Self::Names>;
    /// The payload: the source, its new name and the old name.
    fn data(&mut self, names: Self::Names) -> Self::Data;
    fn signal_source(&mut self, data: &mut Self::Data);
    fn signal_canvas(&mut self, canvas: Self::Canvas, data: &mut Self::Data);
    fn flags(&self, canvas: Self::Canvas) -> u32;
    fn signal_global(&mut self, data: &mut Self::Data);
    fn free_data(&mut self, data: Self::Data);
    fn release(&mut self, canvas: Self::Canvas);
}

/// Rename a source inside its canvas and tell the source, the canvas and,
/// for the main canvas, the core handler. A source with no live canvas is
/// left alone, and so is one that leaves its canvas before the rename (the C
/// put that one back in the name table, or crashed, #7742).
pub fn rename_source(host: &mut impl Host) {
    let Some(canvas) = host.canvas() else {
        return;
    };
    let Some(names) = host.rename(canvas) else {
        host.release(canvas);
        return;
    };
    let mut data = host.data(names);
    host.signal_source(&mut data);
    host.signal_canvas(canvas, &mut data);
    // Read after both callbacks, as the C does.
    if crate::canvas_rules::global_signals(host.flags(canvas)) {
        host.signal_global(&mut data);
    }
    host.free_data(data);
    host.release(canvas);
}
