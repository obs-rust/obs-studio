//! `obs_reset_video()`'s records and the helpers that carry them across the
//! reset, from `libobs/obs-video-reset-repoint.c.h`: every mix's `video_t`
//! with the canvas that owned it, the raw outputs and video encoders moved to
//! the new mixes, and the canvas references released after.
//!
//! The core's mix list, canvas hash, output and encoder lists and their
//! mutexes stay C: [`Videos`] is the seam, and each method is one read, write,
//! lock or reference of the C the helper replaced, in the same order. Nothing
//! here allocates through libobs; the arrays the C callers own are built by
//! the FFI layer.

/// A video mix freed by the reset, and the canvas that owned it. The canvas
/// holds the reference [`Videos::canvas_ref`] added, or none when the old mix
/// belonged to no canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FreedVideo<H> {
    pub video: H,
    pub canvas: Option<H>,
}

/// A video encoder unbound from a freed mix, and the canvas that owned it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnboundEncoder<H> {
    pub encoder: H,
    pub canvas: Option<H>,
}

/// The core the reset helpers read and write: one handle type for the mixes,
/// canvases, outputs and encoders, and one method per C access, in the order
/// the original made it.
pub trait Videos {
    type Handle: Copy + PartialEq;

    fn mixes_lock(&mut self);
    fn mixes_unlock(&mut self);
    fn mix_count(&mut self) -> usize;
    /// The mix's video, or none for a mix that has one neither.
    fn mix_video(&mut self, index: usize) -> Option<Self::Handle>;

    fn canvases_lock(&mut self);
    fn canvases_unlock(&mut self);
    fn canvas_first(&mut self) -> Option<Self::Handle>;
    fn canvas_next(&mut self, canvas: Self::Handle) -> Option<Self::Handle>;
    /// The canvas's own mix video, or none for a canvas without a mix.
    fn canvas_mix_video(&mut self, canvas: Self::Handle) -> Option<Self::Handle>;
    /// Takes one strong reference to the canvas.
    fn canvas_ref(&mut self, canvas: Self::Handle) -> Self::Handle;
    fn canvas_video(&mut self, canvas: Self::Handle) -> Option<Self::Handle>;
    /// Releases one reference; none is a no-op, as `obs_canvas_release(NULL)`
    /// was.
    fn canvas_release(&mut self, canvas: Option<Self::Handle>);

    fn outputs_lock(&mut self);
    fn outputs_unlock(&mut self);
    fn output_first(&mut self) -> Option<Self::Handle>;
    fn output_next(&mut self, output: Self::Handle) -> Option<Self::Handle>;
    fn output_video(&mut self, output: Self::Handle) -> Option<Self::Handle>;
    fn set_output_video(&mut self, output: Self::Handle, video: Option<Self::Handle>);
    fn output_starting(&mut self, output: Self::Handle) -> bool;

    fn encoders_lock(&mut self);
    fn encoders_unlock(&mut self);
    fn encoder_first(&mut self) -> Option<Self::Handle>;
    fn encoder_next(&mut self, encoder: Self::Handle) -> Option<Self::Handle>;
    fn encoder_is_video(&mut self, encoder: Self::Handle) -> bool;
    /// Takes one strong reference to the encoder, or none once it is gone.
    fn encoder_ref(&mut self, encoder: Self::Handle) -> Option<Self::Handle>;
    /// Unbinds the encoder from whichever of `videos` it holds, answering the
    /// one it was bound to, or none when it held none of them.
    fn encoder_unbind(
        &mut self,
        encoder: Self::Handle,
        videos: &[Self::Handle],
    ) -> Option<Self::Handle>;
    fn encoder_release(&mut self, encoder: Self::Handle);
    fn encoder_rebind(&mut self, encoder: Self::Handle, video: Option<Self::Handle>);
}

/// Remembers every mix's `video_t` (and its canvas) before the mixes are
/// freed, so outputs holding one can be moved to the new mixes.
pub fn collect_mix_videos<V: Videos>(_core: &mut V) -> Vec<FreedVideo<V::Handle>> {
    todo!()
}

/// Points every output that held a freed `video_t` at the new mix of the same
/// canvas, or at nothing when that mix is gone (a view), so they never use
/// the freed one. Active outputs block the reset, so only inactive outputs
/// are affected; with nothing freed no list is touched.
pub fn repoint_outputs<V: Videos>(_core: &mut V, _freed: &[FreedVideo<V::Handle>]) {
    todo!()
}

/// Unbinds every inactive video encoder that holds one of the freed mixes,
/// shutting down one that an output initialized and never started
/// (obsproject/obs-studio#12213). Encoders are referenced under the list lock
/// and shut down outside it, because an encoder's destroy can take other
/// locks; with nothing freed no encoder is unbound and every reference is
/// released again.
pub fn unbind_encoders<V: Videos>(
    _core: &mut V,
    _freed: &[FreedVideo<V::Handle>],
) -> Vec<UnboundEncoder<V::Handle>> {
    todo!()
}

/// Binds every unbound encoder back to the new mix of the same canvas, as
/// [`repoint_outputs`] does for raw outputs, or to nothing when that mix is
/// gone (a view), releasing each reference. The freed list's canvas
/// references are released after this.
pub fn rebind_encoders<V: Videos>(_core: &mut V, _unbound: &[UnboundEncoder<V::Handle>]) {
    todo!()
}

/// Whether an output is starting (a stream still connecting), reconnecting or
/// delaying: it has its encoders initialized for the current video and uses
/// it as soon as it connects, although no encoder is active yet.
pub fn outputs_starting<V: Videos>(_core: &mut V) -> bool {
    todo!()
}

/// Drops the canvas reference of every freed mix; the array itself belongs to
/// the caller, which frees it.
pub fn release_freed_videos<V: Videos>(_core: &mut V, _freed: &[FreedVideo<V::Handle>]) {
    todo!()
}
