//! `obs_output_release()` and `obs_output_get_ref()`
//! (`libobs/obs-output-strong-ref.c.h`, #6216).
//!
//! A release drops one strong owner on the output's control and, only on the
//! step that takes the strong count to -1, destroys the output and then
//! releases the control's own weak reference, in that order: `get_context_by_name`
//! in `obs.c` relies on the weak reference outliving the context entry.
//! `obs_output_get_ref` promotes through the control with
//! `obs_weak_output_get_output()`, which succeeds only while the strong count
//! is nonnegative. A NULL output is silent and gives NULL.
//!
//! The private output and control layouts, and the static inline
//! `obs_ref_release` of `obs-internal.h`, stay in C behind [`Host`].

/// Private output and control operations supplied by the C boundary.
pub trait Host {
    type Output: Copy;
    type Control: Copy;

    /// The output's own weak control (`output->context.control`). A live
    /// output has one, as in C.
    fn control(&mut self, output: Self::Output) -> Self::Control;
    /// Drop a strong count; `true` only on the exact step to -1.
    fn release_strong(&mut self, control: Self::Control) -> bool;
    /// `obs_output_destroy()`, exactly once, after the final release.
    fn destroy(&mut self, output: Self::Output);
    /// `obs_weak_output_release()` of the control's own weak reference, after
    /// destroy returned.
    fn release_weak(&mut self, control: Self::Control);
    /// `obs_weak_output_get_output()`: a new strong owner of the stored
    /// output, or `None` once the control has expired.
    fn get_output(&mut self, control: Self::Control) -> Option<Self::Output>;
}

/// `obs_output_release`: release one strong owner; `None` is a silent no-op.
pub fn release<H: Host>(host: &mut H, output: Option<H::Output>) {
    let Some(output) = output else {
        return;
    };
    let control = host.control(output);
    if host.release_strong(control) {
        host.destroy(output);
        host.release_weak(control);
    }
}

/// `obs_output_get_ref`: retain the output behind an existing strong
/// reference; `None` is NULL.
pub fn get_ref<H: Host>(host: &mut H, output: Option<H::Output>) -> Option<H::Output> {
    let output = output?;
    let control = host.control(output);
    host.get_output(control)
}
