//! Encoder strong ownership and weak-control promotion.
//!
//! A release drops the encoder's strong count and, only on the step that takes
//! it to -1, destroys the encoder before releasing the control's own weak
//! reference. That order matters: `get_context_by_name` in `obs.c` relies on
//! the weak reference outliving the context entry.
//!
//! The private encoder and control layouts, and the static inline count
//! helpers in `obs-internal.h`, stay in C behind the boundary's [`Host`].

/// Private encoder and control operations supplied by the C boundary.
pub trait Host {
    type Encoder: Copy;
    type Control: Copy;

    /// The encoder's own weak control (`encoder->context.control`). A live
    /// encoder has one, as in C.
    fn control(&mut self, encoder: Self::Encoder) -> Self::Control;
    /// Drop a strong count; `true` only on the exact step to -1.
    fn release_strong(&mut self, control: Self::Control) -> bool;
    /// Destroy the encoder exactly once, after the final release.
    fn destroy(&mut self, encoder: Self::Encoder);
    /// Release the control's own weak reference, after destroy returned.
    fn release_weak(&mut self, control: Self::Control);
    /// Raise the strong count unless the control has expired.
    fn promote(&mut self, control: Self::Control) -> bool;
    /// The encoder stored in the control, if any.
    fn encoder(&mut self, control: Self::Control) -> Option<Self::Encoder>;
}

/// Release one strong encoder owner; `None` is a silent no-op.
pub fn release<H: Host>(host: &mut H, encoder: Option<H::Encoder>) {
    let Some(encoder) = encoder else {
        return;
    };
    let control = host.control(encoder);
    if host.release_strong(control) {
        host.destroy(encoder);
        host.release_weak(control);
    }
}

/// Retain the encoder behind an existing strong reference; `None` is NULL.
pub fn get_ref<H: Host>(host: &mut H, encoder: Option<H::Encoder>) -> Option<H::Encoder> {
    let encoder = encoder?;
    let control = host.control(encoder);
    get_encoder(host, Some(control))
}

/// Promote a weak control to a strong reference; `None` is a NULL handle.
pub fn get_encoder<H: Host>(host: &mut H, control: Option<H::Control>) -> Option<H::Encoder> {
    let control = control?;
    if host.promote(control) {
        host.encoder(control)
    } else {
        None
    }
}
