//! Canvas source rename orchestration (`obs_canvas_rename_source`, #6593).
//! C keeps the source and canvas layouts, the canvas name table and the
//! signal handlers; this decides what runs and in which order.

/// Operations on the source being renamed, its canvas and the core handler.
pub trait Host {
    /// A strong reference to the source's canvas.
    type Canvas: Copy;
    /// A copy of the old name, made before the context is renamed.
    type Previous;
    /// The signal payload, shared by every notification.
    type Data;
    /// The canvas behind the source's weak reference, if it is still alive.
    fn canvas(&mut self) -> Option<Self::Canvas>;
    fn save_previous(&mut self) -> Self::Previous;
    /// Rename the source's context in the canvas name table.
    fn rename(&mut self, canvas: Self::Canvas);
    /// The payload: the source, its new name read back and the old name.
    fn data(&mut self, previous: &Self::Previous) -> Self::Data;
    fn signal_source(&mut self, data: &mut Self::Data);
    fn signal_canvas(&mut self, canvas: Self::Canvas, data: &mut Self::Data);
    fn flags(&self, canvas: Self::Canvas) -> u32;
    fn signal_global(&mut self, data: &mut Self::Data);
    fn free_data(&mut self, data: Self::Data);
    fn free_previous(&mut self, previous: Self::Previous);
    fn release(&mut self, canvas: Self::Canvas);
}

/// Rename a source inside its canvas and tell the source, the canvas and,
/// for the main canvas, the core handler. A source with no live canvas is
/// left alone.
pub fn rename_source(host: &mut impl Host) {
    let Some(canvas) = host.canvas() else {
        return;
    };
    let previous = host.save_previous();
    host.rename(canvas);
    let mut data = host.data(&previous);
    host.signal_source(&mut data);
    host.signal_canvas(canvas, &mut data);
    // Read after both callbacks, as the C does.
    if crate::canvas_rules::global_signals(host.flags(canvas)) {
        host.signal_global(&mut data);
    }
    host.free_data(data);
    host.free_previous(previous);
    host.release(canvas);
}
