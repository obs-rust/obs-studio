//! Safe core of `obs_canvas_set_channel` (#7080): C owns the canvas, view and
//! source layouts, the view lock and the signal handlers; this module only
//! decides which of its operations run, and in which order.

use crate::canvas_rules::{channel_ok, global_signals};

/// One C operation of a channel replacement, in the original's order.
pub trait Host {
    /// The canvas whose channel is replaced.
    type Canvas: Copy;
    /// The canvas's view, addressed without borrowing the canvas layout.
    type View: Copy;
    /// A source pointer, compared by identity; `None` is the C's NULL.
    type Source: Copy + Eq;
    /// The `channel_change` payload shared by both signals.
    type Data;

    /// `&canvas->view`.
    fn view(&mut self, canvas: Self::Canvas) -> Self::View;
    fn lock(&mut self, view: Self::View);
    fn source_get_ref(&mut self, source: Option<Self::Source>) -> Option<Self::Source>;
    fn view_channel(&mut self, view: Self::View, channel: u32) -> Option<Self::Source>;
    fn source_release(&mut self, source: Option<Self::Source>);
    fn unlock(&mut self, view: Self::View);

    /// The four `calldata_set_*` fields of the original: canvas, channel,
    /// prev_source, source.
    fn data(
        &mut self,
        canvas: Self::Canvas,
        channel: u32,
        prev_source: Option<Self::Source>,
        source: Option<Self::Source>,
    ) -> Self::Data;
    fn signal_local(&mut self, canvas: Self::Canvas, data: &mut Self::Data);
    /// Read after the local signal, as the original reads `canvas->flags`.
    fn flags(&mut self, canvas: Self::Canvas) -> u32;
    fn signal_global(&mut self, data: &mut Self::Data);

    /// `calldata_get_ptr(data, "source", &source)` after both signals: a
    /// callback may have replaced the source, including with NULL.
    fn source_after_signals(
        &mut self,
        data: &Self::Data,
        current: Option<Self::Source>,
    ) -> Option<Self::Source>;
    fn view_set_channel(&mut self, view: Self::View, channel: u32, source: Option<Self::Source>);
    fn free_data(&mut self, data: Self::Data);
    fn view_get_type(&mut self, view: Self::View) -> u32;
    fn source_activate(&mut self, source: Self::Source, view_type: u32);
    fn source_deactivate(&mut self, source: Self::Source, view_type: u32);
}

/// Replace `canvas`'s `channel` with `source`: one local signal, a global one
/// for a main canvas, and the reference-level activation changes. An invalid
/// channel is refused; reinstalling the same source is a reference-only no-op.
pub fn set_channel<H: Host>(
    host: &mut H,
    canvas: H::Canvas,
    channel: u32,
    source: Option<H::Source>,
) {
    if !channel_ok(channel) {
        return;
    }

    let view = host.view(canvas);
    host.lock(view);

    let source = host.source_get_ref(source);
    let prev_source = host.view_channel(view, channel);

    if source == prev_source {
        host.source_release(source);
        host.unlock(view);
        return;
    }

    let mut data = host.data(canvas, channel, prev_source, source);
    host.signal_local(canvas, &mut data);
    if global_signals(host.flags(canvas)) {
        host.signal_global(&mut data);
    }

    let source = host.source_after_signals(&data, source);
    host.view_set_channel(view, channel, source);

    host.free_data(data);
    host.unlock(view);

    if let Some(source) = source {
        let view_type = host.view_get_type(view);
        host.source_activate(source, view_type);
    }

    if let Some(prev_source) = prev_source {
        let view_type = host.view_get_type(view);
        host.source_deactivate(prev_source, view_type);
        host.source_release(Some(prev_source));
    }
}
