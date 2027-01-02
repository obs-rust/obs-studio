//! Port of `libobs/obs-view-api.c.h` (#1933): a view's channel table, the
//! activation of the sources it holds, and its video mixes.
//!
//! The channel table and view type are [`State`], owned here behind the
//! `state` slot appended to `struct obs_view` (#6149); the C reference keeps
//! the same values in legacy fields, and the hybrid mirrors them there so a
//! view built without a state still reads and writes what it always did.
//! `struct obs_view` stays C, embedded in `struct obs_canvas`; so do the
//! mutex, the sources and the video mixes list. The core reaches all of them
//! through a [`Host`], one step per call, so every lock, reference and
//! activation happens in the C's order. Handles are the C pointers as
//! addresses; 0 is NULL.
//!
//! The C asserts `channel < MAX_CHANNELS` before it checks the view; release
//! builds then return. The port has no assert: an out-of-range channel
//! returns as the release C does.

/// A C pointer as an address; 0 is NULL.
pub type Handle = usize;

/// `MAX_CHANNELS` in `obs-defs.h`.
pub const MAX_CHANNELS: usize = 64;

/// `enum view_type` in `obs-internal.h`.
pub const MAIN_VIEW: u32 = 1;
/// `enum view_type` in `obs-internal.h`.
pub const AUX_VIEW: u32 = 2;

/// A view's state, behind the `state` slot appended to `struct obs_view`.
///
/// The C reference keeps the same channels and type in its own fields; the
/// hybrid allocates this [`State`] with `obs_view_init` and frees it with
/// `obs_view_free`. The mutex stays C: it is shared by both builds and is not
/// part of this state.
#[derive(Debug)]
pub struct State {
    channels: [Handle; MAX_CHANNELS],
    view_type: u32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            channels: [0; MAX_CHANNELS],
            view_type: 0,
        }
    }
}

impl State {
    /// The view's `enum view_type` (`INVALID_VIEW` until `obs_view_init`).
    pub fn view_type(&self) -> u32 {
        self.view_type
    }

    /// Sets the view's `enum view_type`.
    pub fn set_view_type(&mut self, view_type: u32) {
        self.view_type = view_type;
    }

    /// The source in `channel`, 0 for an empty channel or one past
    /// `MAX_CHANNELS` (the C's release-build check).
    pub fn channel(&self, channel: usize) -> Handle {
        self.channels.get(channel).copied().unwrap_or(0)
    }

    /// Stores `source` in `channel`; past `MAX_CHANNELS` does nothing, as the
    /// C's release-build check does.
    pub fn set_channel(&mut self, channel: usize, source: Handle) {
        if let Some(slot) = self.channels.get_mut(channel) {
            *slot = source;
        }
    }

    /// A bitmask of the channels that hold a source: bit `i` is set when
    /// channel `i` is non-NULL (#6576).
    pub fn occupied_channels(&self) -> u64 {
        occupied_mask(|i| self.channels[i])
    }

    /// `memset(view->channels, 0, ...)`.
    pub fn clear_channels(&mut self) {
        self.channels.fill(0);
    }
}

/// The C steps a view takes. libobs implements them in `obs-view.c` and
/// `obs-source.c`; the tests record them.
pub trait Host {
    /// `bzalloc(sizeof(struct obs_view))`.
    fn alloc_view(&self) -> Handle;
    /// `bfree(view)`.
    fn free_view(&self, view: Handle);
    /// Initialises the channel mutex; false when `pthread_mutex_init` fails.
    fn mutex_init(&self, view: Handle) -> bool;
    fn mutex_destroy(&self, view: Handle);
    /// Allocates the view's [`State`] behind `struct obs_view.state`.
    fn state_init(&self, view: Handle);
    /// Frees it; a view whose mutex never initialised has no state.
    fn state_free(&self, view: Handle);
    fn lock(&self, view: Handle);
    fn unlock(&self, view: Handle);
    fn view_type(&self, view: Handle) -> u32;
    fn set_view_type(&self, view: Handle, view_type: u32);
    fn channel(&self, view: Handle, channel: usize) -> Handle;
    fn set_channel(&self, view: Handle, channel: usize, source: Handle);
    /// `memset(view->channels, 0, ...)`.
    fn clear_channels(&self, view: Handle);
    /// The occupied-channel bitmask (bit `i` set when channel `i` holds a
    /// source), read in one step under the caller's lock (#6576).
    fn occupied_channels(&self, view: Handle) -> u64;
    /// `blog(LOG_ERROR, "obs_view_init: Failed to create mutex")`.
    fn log_mutex_failed(&self);

    /// `obs_source_get_ref`: NULL for NULL or a source being destroyed.
    fn source_get_ref(&self, source: Handle) -> Handle;
    fn source_release(&self, source: Handle);
    fn source_activate(&self, source: Handle, view_type: u32);
    fn source_deactivate(&self, source: Handle, view_type: u32);
    fn source_video_render(&self, source: Handle);
    /// `source->removed`.
    fn source_removed(&self, source: Handle) -> bool;

    /// The main canvas mix's `obs_video_info`, or 0 with no mix.
    fn main_mix_info(&self) -> Handle;
    /// Creates a mix for the view and lists it; its `video_t`, or 0.
    fn mix_add(&self, view: Handle, ovi: Handle) -> Handle;
    fn mixes_lock(&self);
    fn mixes_unlock(&self);
    fn mix_count(&self) -> usize;
    fn mix_view(&self, index: usize) -> Handle;
    /// The mix's `video_t`, or 0 for a mix without a video.
    fn mix_video(&self, index: usize) -> Handle;
    fn mix_clear_view(&self, index: usize);
    fn outputs_lock(&self);
    fn outputs_unlock(&self);
    /// The first output in the core's list, or 0 for an empty list.
    fn output_first(&self) -> Handle;
    /// The output after `output` in the core's list, or 0 at the end.
    fn output_next(&self, output: Handle) -> Handle;
    /// `output->video`, or 0 for an output without a video.
    fn output_video(&self, output: Handle) -> Handle;
    fn output_set_video(&self, output: Handle, video: Handle);
    fn encoders_lock(&self);
    fn encoders_unlock(&self);
    /// The first encoder in the core's list, or 0 for an empty list.
    fn encoder_first(&self) -> Handle;
    /// The encoder after `encoder` in the core's list, or 0 at the end.
    fn encoder_next(&self, encoder: Handle) -> Handle;
    /// `encoder->media`, or 0 for an encoder without one.
    fn encoder_media(&self, encoder: Handle) -> Handle;
    fn encoder_set_media(&self, encoder: Handle, media: Handle);
    /// Frees `encoder->fps_override`, the child `video_t` its frame rate
    /// divisor made of its media, and clears it; nothing without one.
    fn encoder_drop_fps_override(&self, encoder: Handle);
    fn mix_info(&self, index: usize) -> Handle;
}

/// `obs_view_init`: the mutex, then the type. False for a NULL view or a
/// failed mutex (logged).
pub fn init<H: Host>(host: &H, view: Handle, view_type: u32) -> bool {
    if view == 0 {
        return false;
    }
    if !host.mutex_init(view) {
        host.log_mutex_failed();
        return false;
    }
    host.state_init(view);
    host.set_view_type(view, view_type);
    true
}

/// `obs_view_create`: an aux view, or 0 when its mutex fails.
pub fn create<H: Host>(host: &H) -> Handle {
    let view = host.alloc_view();
    if !init(host, view, AUX_VIEW) {
        host.free_view(view);
        return 0;
    }
    view
}

/// `obs_view_free`: deactivates and releases every channel's source, then
/// clears the channels and destroys the mutex. The view is not freed.
pub fn free<H: Host>(host: &H, view: Handle) {
    if view == 0 {
        return;
    }
    for i in 0..MAX_CHANNELS {
        let source = host.channel(view, i);
        if source != 0 {
            host.source_deactivate(source, host.view_type(view));
            host.source_release(source);
        }
    }
    host.clear_channels(view);
    host.mutex_destroy(view);
    host.state_free(view);
}

/// `obs_view_destroy`: [`free`], then the allocation.
pub fn destroy<H: Host>(host: &H, view: Handle) {
    if view != 0 {
        free(host, view);
        host.free_view(view);
    }
}

/// `obs_view_get_source`: a new reference to the channel's source.
pub fn get_source<H: Host>(host: &H, view: Handle, channel: u32) -> Handle {
    let Some(channel) = channel_index(view, channel) else {
        return 0;
    };
    host.lock(view);
    let source = host.source_get_ref(host.channel(view, channel));
    host.unlock(view);
    source
}

/// `obs_view_set_source`: takes a reference to `source` and swaps it in
/// under the lock; after it, activates the new source and deactivates and
/// releases the old one.
pub fn set_source<H: Host>(host: &H, view: Handle, channel: u32, source: Handle) {
    let Some(channel) = channel_index(view, channel) else {
        return;
    };
    host.lock(view);
    let source = host.source_get_ref(source);
    let prev = host.channel(view, channel);
    host.set_channel(view, channel, source);
    host.unlock(view);

    if source != 0 {
        host.source_activate(source, host.view_type(view));
    }
    if prev != 0 {
        host.source_deactivate(prev, host.view_type(view));
        host.source_release(prev);
    }
}

/// `obs_view_render`: under the lock, drops (releases, without
/// deactivating) each removed source and renders the others.
pub fn render<H: Host>(host: &H, view: Handle) {
    if view == 0 {
        return;
    }
    host.lock(view);
    // One occupied-channel snapshot instead of MAX_CHANNELS reads across the
    // seam (#6576). A source callback (release or render) may change the
    // table, which the C sees by re-reading each channel, so each set bit is
    // re-read before use and the channels above it are re-snapshotted after
    // every callback. Channels are visited in ascending order, as in the C.
    let mut occupied = host.occupied_channels(view);
    while occupied != 0 {
        let i = occupied.trailing_zeros() as usize;
        let source = host.channel(view, i);
        if source != 0 {
            if host.source_removed(source) {
                host.source_release(source);
                host.set_channel(view, i, 0);
            } else {
                host.source_video_render(source);
            }
        }
        if i + 1 >= MAX_CHANNELS {
            break;
        }
        let above = !((1u64 << (i + 1)) - 1);
        occupied = if source == 0 {
            occupied & above
        } else {
            host.occupied_channels(view) & above
        };
    }
    host.unlock(view);
}

/// `obs_view_add`: [`add2`] with the main canvas mix's video info.
pub fn add<H: Host>(host: &H, view: Handle) -> Handle {
    let ovi = host.main_mix_info();
    if ovi == 0 {
        return 0;
    }
    add2(host, view, ovi)
}

/// `obs_view_add2`: a new mix for the view.
pub fn add2<H: Host>(host: &H, view: Handle, ovi: Handle) -> Handle {
    if view == 0 || ovi == 0 {
        return 0;
    }
    host.mix_add(view, ovi)
}

/// `obs_view_detach_outputs`: detach every output and every encoder that
/// holds one of the view's `video_t`s, on the caller's thread (#6487, #7015,
/// #7707). The mixes are collected under the mixes lock, the matching
/// outputs cleared under the outputs lock and the matching encoders under
/// the encoders lock, one lock after the other, never nested. A matching
/// encoder also loses the child its frame rate divisor made of the video,
/// which `obs_encoder_video()` would return first.
pub fn detach_outputs<H: Host>(host: &H, view: Handle) {
    let mut videos = Vec::new();
    host.mixes_lock();
    for i in 0..host.mix_count() {
        if host.mix_view(i) == view {
            let video = host.mix_video(i);
            if video != 0 {
                videos.push(video);
            }
        }
    }
    host.mixes_unlock();

    if videos.is_empty() {
        return;
    }
    host.outputs_lock();
    let mut output = host.output_first();
    while output != 0 {
        if videos.contains(&host.output_video(output)) {
            host.output_set_video(output, 0);
        }
        output = host.output_next(output);
    }
    host.outputs_unlock();

    host.encoders_lock();
    let mut encoder = host.encoder_first();
    while encoder != 0 {
        if videos.contains(&host.encoder_media(encoder)) {
            host.encoder_set_media(encoder, 0);
            host.encoder_drop_fps_override(encoder);
        }
        encoder = host.encoder_next(encoder);
    }
    host.encoders_unlock();
}

/// `obs_view_remove`: detaches the outputs on the view's `video_t`s, then
/// the view from every mix that renders it. The outputs are detached here,
/// on the caller's thread, not when the graphics thread frees the mix
/// (#7015).
pub fn remove<H: Host>(host: &H, view: Handle) {
    if view == 0 {
        return;
    }
    detach_outputs(host, view);
    host.mixes_lock();
    for i in 0..host.mix_count() {
        if host.mix_view(i) == view {
            host.mix_clear_view(i);
        }
    }
    host.mixes_unlock();
}

/// `obs_view_enum_video_info`: the video info of each of the view's mixes,
/// until `f` returns false. The mix count is read once, as the C does.
pub fn enum_video_info<H: Host>(host: &H, view: Handle, mut f: impl FnMut(Handle) -> bool) {
    host.mixes_lock();
    for i in 0..host.mix_count() {
        if host.mix_view(i) != view {
            continue;
        }
        if !f(host.mix_info(i)) {
            break;
        }
    }
    host.mixes_unlock();
}

/// The channel as an index, or None for a NULL view or a channel past
/// `MAX_CHANNELS` (the C's checks after its assert).
fn channel_index(view: Handle, channel: u32) -> Option<usize> {
    let channel = usize::try_from(channel).ok()?;
    (view != 0 && channel < MAX_CHANNELS).then_some(channel)
}

/// The occupied-channel bitmask over a channel reader: bit `i` is set when
/// `channel(i)` is non-NULL, for `i < MAX_CHANNELS` (64, one `u64`).
pub fn occupied_mask(mut channel: impl FnMut(usize) -> Handle) -> u64 {
    const _: () = assert!(MAX_CHANNELS <= 64);
    let mut mask = 0u64;
    for i in 0..MAX_CHANNELS {
        if channel(i) != 0 {
            mask |= 1 << i;
        }
    }
    mask
}
