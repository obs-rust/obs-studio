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
    /// Takes one strong reference, or none when the encoder has gone.
    fn encoder_ref(&mut self, encoder: Self::Handle) -> Option<Self::Handle>;
    /// Unbinds the encoder from every one of `videos`, and answers the one it
    /// was bound to; the encoder is shut down there when an output
    /// initialized it and never started it (obsproject/obs-studio#12213).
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
pub fn collect_mix_videos<V: Videos>(core: &mut V) -> Vec<FreedVideo<V::Handle>> {
    let mut freed = Vec::new();

    core.mixes_lock();
    for index in 0..core.mix_count() {
        if let Some(video) = core.mix_video(index) {
            freed.push(FreedVideo {
                video,
                canvas: None,
            });
        }
    }
    core.mixes_unlock();

    // Walk the canvases the way the C's obs_free_canvas_mixes() and
    // restore_canvases() do: those are the canvases that get a new mix.
    core.canvases_lock();
    let mut canvas = core.canvas_first();
    while let Some(current) = canvas {
        if let Some(video) = core.canvas_mix_video(current)
            && let Some(entry) = freed.iter_mut().find(|entry| entry.video == video)
        {
            entry.canvas = Some(core.canvas_ref(current));
        }
        canvas = core.canvas_next(current);
    }
    core.canvases_unlock();

    freed
}

/// Points every output that held a freed `video_t` at the new mix of the same
/// canvas, or at nothing when that mix is gone (a view), so they never use
/// the freed one. Active outputs block the reset, so only inactive outputs
/// are affected; with nothing freed no list is touched.
pub fn repoint_outputs<V: Videos>(core: &mut V, freed: &[FreedVideo<V::Handle>]) {
    if freed.is_empty() {
        return;
    }

    core.outputs_lock();
    let mut output = core.output_first();
    while let Some(current) = output {
        if let Some(video) = core.output_video(current)
            && let Some(entry) = freed.iter().find(|entry| entry.video == video)
        {
            let target = entry.canvas.and_then(|canvas| core.canvas_video(canvas));
            core.set_output_video(current, target);
        }
        output = core.output_next(current);
    }
    core.outputs_unlock();
}

/// Unbinds every inactive video encoder that holds one of the freed mixes,
/// shutting down one that an output initialized and never started
/// (obsproject/obs-studio#12213). Encoders are referenced under the list lock
/// and shut down outside it, because an encoder's destroy can take other
/// locks; with nothing freed no encoder is unbound and every reference is
/// released again.
pub fn unbind_encoders<V: Videos>(
    core: &mut V,
    freed: &[FreedVideo<V::Handle>],
) -> Vec<UnboundEncoder<V::Handle>> {
    let videos: Vec<V::Handle> = freed.iter().map(|entry| entry.video).collect();
    let mut encoders = Vec::new();

    core.encoders_lock();
    let mut encoder = core.encoder_first();
    while let Some(current) = encoder {
        if core.encoder_is_video(current)
            && let Some(reference) = core.encoder_ref(current)
        {
            encoders.push(reference);
        }
        encoder = core.encoder_next(current);
    }
    core.encoders_unlock();

    let mut unbound = Vec::new();
    for encoder in encoders {
        let video = if freed.is_empty() {
            None
        } else {
            core.encoder_unbind(encoder, &videos)
        };
        let Some(video) = video else {
            core.encoder_release(encoder);
            continue;
        };
        let canvas = freed
            .iter()
            .find(|entry| entry.video == video)
            .and_then(|entry| entry.canvas);
        unbound.push(UnboundEncoder { encoder, canvas });
    }
    unbound
}

/// Binds every unbound encoder back to the new mix of the same canvas, as
/// [`repoint_outputs`] does for raw outputs, or to nothing when that mix is
/// gone (a view), releasing each reference. The freed list's canvas
/// references are released after this.
pub fn rebind_encoders<V: Videos>(core: &mut V, unbound: &[UnboundEncoder<V::Handle>]) {
    for entry in unbound {
        let video = entry.canvas.and_then(|canvas| core.canvas_video(canvas));
        core.encoder_rebind(entry.encoder, video);
        core.encoder_release(entry.encoder);
    }
}

/// Whether an output is starting (a stream still connecting), reconnecting or
/// delaying: it has its encoders initialized for the current video and uses
/// it as soon as it connects, although no encoder is active yet.
pub fn outputs_starting<V: Videos>(core: &mut V) -> bool {
    let mut starting = false;

    core.outputs_lock();
    let mut output = core.output_first();
    while let Some(current) = output {
        starting = core.output_starting(current);
        if starting {
            break;
        }
        output = core.output_next(current);
    }
    core.outputs_unlock();

    starting
}

/// `obs_canvas_reset_video()`'s carry (#7707): the canvas's own mix video is
/// freed by `reset`, so the inactive outputs and video encoders that hold it
/// move to the canvas's new mix, or to nothing when the reset left it none,
/// as [`collect_mix_videos`] to [`release_freed_videos`] move them across
/// `obs_reset_video()`. The C freed the mix under them. A canvas without a
/// mix frees nothing, and only `reset` runs. Answers what `reset` answered.
/// The caller holds the canvas, so its mix video is read without the
/// canvases' lock, as `obs_canvas_get_video()` reads it.
pub fn reset_canvas<V: Videos>(
    core: &mut V,
    canvas: V::Handle,
    reset: impl FnOnce(&mut V) -> bool,
) -> bool {
    let Some(video) = core.canvas_mix_video(canvas) else {
        return reset(core);
    };
    let freed = [FreedVideo {
        video,
        canvas: Some(core.canvas_ref(canvas)),
    }];

    let unbound = unbind_encoders(core, &freed);
    let reset_done = reset(core);
    repoint_outputs(core, &freed);
    rebind_encoders(core, &unbound);
    release_freed_videos(core, &freed);
    reset_done
}

/// Drops the canvas reference of every freed mix; the array itself belongs to
/// the caller, which frees it.
pub fn release_freed_videos<V: Videos>(core: &mut V, freed: &[FreedVideo<V::Handle>]) {
    for entry in freed {
        core.canvas_release(entry.canvas);
    }
}
