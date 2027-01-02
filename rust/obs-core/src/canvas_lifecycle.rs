//! Safe core of `libobs/obs-canvas-lifecycle.c.h` (the canvas creator, the
//! main-canvas entry, the destroy callback and the internal video-mix reset)
//! and of `libobs/obs-canvas-public-constructors.c.h` and
//! `libobs/obs-canvas-save-load.c.h`, which call the creator: a canvas's
//! construction, destruction and persisted form.
//!
//! [`create_internal`] allocates, stores the flags, initializes the context
//! (a failure has already freed it), adds the canvas signal array, makes the
//! sources mutex recursive, initializes the view from
//! [`canvas_rules::main_view`], installs the destroy control, copies the
//! video info and creates and lists the mix when one was passed, inserts the
//! UUID, and for a public canvas inserts the name and signals
//! `canvas_create`; then it logs and returns the canvas. Each failure path
//! frees exactly what the C freed.
//!
//! [`destroy`] signals `canvas_destroy` (local `destroy`), clears the mix,
//! reads the source list, empties it, and walks every entry taken before the
//! clear: a source still waiting on the canvas's mutex is handed to the
//! core's source mutex, and a scene on a [`canvas_rules::holds_scenes`]
//! canvas is collected. Only after the walk are the collected scenes
//! released, in list order, because a scene's release can free a later
//! entry its item owned (#6439). Then the UUID and, for
//! a public canvas, the name leave their tables, the destroy is logged, and
//! the mutex, context, view and allocation are freed, in that order.
//!
//! [`reset_video_internal`] clears the mix, stores the info, creates and
//! lists the mix, signals `canvas_video_reset` and reports whether one
//! exists.
//!
//! [`create`] and [`create_private`] mask the flags through
//! [`canvas_rules::public_flags`] and create with no UUID, public or private.
//! [`create_main`] uses the static main name and UUID and
//! [`canvas_rules::main_flags`], with no video info.
//!
//! [`save`] refuses a canvas [`canvas_rules::saves`] rejects, else writes
//! `name`, `uuid`, `private` and `flags` in that order. [`load`] reads the
//! same four keys in that order, truncates the saved `int64` to `uint32_t`
//! (characterized, not endorsed: the C keeps the low word, so high bits
//! vanish and a negative value keeps its low word), masks it and creates
//! without video info.
//!
//! The canvas, the core's tables, the view, the mix list, the signal
//! handler, the source list and its mutex, the allocations, the context and
//! the log stay C, reached one access at a time through [`Host`]. The struct
//! layout is never mirrored here.
//!
//! One intentional difference from C: the C walk released each scene before
//! reading the next entry, which read freed memory when a scene's release
//! freed a listed group (#6439). The scenes released and their order are
//! unchanged.
//!
//! Another one, which only a second thread can tell: before the canvas is
//! freed, the destroy waits for the size reads that take no reference (#7763). A destroy that begins on
//! the graphics or audio thread while the mix list is locked goes to the
//! destruction queue, because that thread may hold the lock itself (#7763).

#![deny(
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

/// What the lifecycle reads, stores, allocates, frees, logs and signals, in
/// the order it does it. The canvas, its context, the view, the mix and its
/// list, the source list and its mutex, the tables and the core are the
/// host's.
pub trait Host {
    /// A `struct obs_canvas *`.
    type Canvas: Copy;
    /// A `struct obs_video_info *`, borrowed for one copy.
    type Info: Copy;
    /// An `obs_data_t *`.
    type Data: Copy;
    /// A `const char *`, possibly NULL, borrowed for the call.
    type Str: Copy;
    /// A `struct obs_source *`.
    type Source: Copy;

    // Creation.

    /// `bzalloc(sizeof(struct obs_canvas))`.
    fn allocate(&mut self) -> Self::Canvas;
    /// `bfree(canvas)`.
    fn free(&mut self, canvas: Self::Canvas);
    /// `canvas->flags = flags`.
    fn set_flags(&mut self, canvas: Self::Canvas, flags: u32);
    /// One read of `canvas->flags`.
    fn flags(&mut self, canvas: Self::Canvas) -> u32;
    /// `obs_context_data_init(&canvas->context, OBS_OBJ_TYPE_CANVAS, NULL,
    /// name, uuid, NULL, private)`; on false the context is already freed.
    fn context_init(
        &mut self,
        canvas: Self::Canvas,
        name: Self::Str,
        uuid: Self::Str,
        private: bool,
    ) -> bool;
    /// `obs_context_data_free(&canvas->context)`.
    fn context_free(&mut self, canvas: Self::Canvas);
    /// `signal_handler_add_array(canvas->context.signals, canvas_signals)`.
    fn add_signals(&mut self, canvas: Self::Canvas) -> bool;
    /// `pthread_mutex_init_recursive(&canvas->sources_mutex) == 0`.
    fn init_mutex(&mut self, canvas: Self::Canvas) -> bool;
    /// `obs_view_init(&canvas->view, main_view ? MAIN_VIEW : AUX_VIEW)`.
    fn view_init(&mut self, canvas: Self::Canvas, main_view: bool);
    /// `obs_context_init_control(&canvas->context, canvas,
    /// (obs_destroy_cb)obs_canvas_destroy)`.
    fn init_control(&mut self, canvas: Self::Canvas);
    /// `canvas->ovi = *ovi`.
    fn store_info(&mut self, canvas: Self::Canvas, info: Self::Info);
    /// `canvas->mix = obs_create_video_mix(&canvas->ovi)` and, when it
    /// exists, its view and `mix_audio` set and it pushed on
    /// `obs->video.mixes` under `mixes_mutex`.
    fn create_mix(&mut self, canvas: Self::Canvas);
    /// `obs_context_data_insert_uuid(&canvas->context,
    /// &obs->data.canvases_mutex, &obs->data.canvases)`.
    fn insert_uuid(&mut self, canvas: Self::Canvas);
    /// `obs_context_data_insert_name(&canvas->context,
    /// &obs->data.canvases_mutex, &obs->data.named_canvases)`.
    fn insert_name(&mut self, canvas: Self::Canvas);
    /// `canvas_dosignal(canvas, "canvas_create", NULL)`.
    fn signal_create(&mut self, canvas: Self::Canvas);
    /// The C's creation log line, reading `canvas->context.name` and
    /// `canvas->context.uuid`.
    fn log_created(&mut self, canvas: Self::Canvas, private: bool);

    // Destruction.

    /// `canvas_dosignal(canvas, "canvas_destroy", "destroy")`.
    fn signal_destroy(&mut self, canvas: Self::Canvas);
    /// `obs_canvas_clear_mix(canvas)`.
    fn clear_mix(&mut self, canvas: Self::Canvas);
    /// The destroy's step for the canvas's mix (#7707): detach the outputs and
    /// encoders on its `video_t` and take the mix off the canvas's view, as
    /// `obs_view_remove(&canvas->view)` does, then clear `canvas->mix`. The
    /// graphics thread stops the mix's GPU encode thread and frees it.
    fn remove_mix(&mut self, canvas: Self::Canvas);
    /// `pthread_mutex_lock(&canvas->sources_mutex)`.
    fn lock_sources(&mut self, canvas: Self::Canvas);
    /// `pthread_mutex_unlock(&canvas->sources_mutex)`.
    fn unlock_sources(&mut self, canvas: Self::Canvas);
    /// Take the oldest source out of the canvas's list.
    fn take_source(&mut self, canvas: Self::Canvas) -> Option<Self::Source>;
    /// `source->context.mutex == &canvas->sources_mutex`.
    fn source_waits_on_canvas(&mut self, source: Self::Source, canvas: Self::Canvas) -> bool;
    /// `source->context.mutex = &obs->data.sources_mutex`.
    fn source_wait_on_global(&mut self, source: Self::Source);
    /// The source is out of the list: `listed_in_canvas = false` under its
    /// link lock.
    fn source_unlisted(&mut self, source: Self::Source);
    /// `obs_source_is_scene(source)`.
    fn source_is_scene(&mut self, source: Self::Source) -> bool;
    /// `obs_source_release(source)`.
    fn release_source(&mut self, source: Self::Source);
    /// `obs_context_data_remove_uuid(&canvas->context,
    /// &obs->data.canvases_mutex, &obs->data.canvases)`.
    fn remove_uuid(&mut self, canvas: Self::Canvas);
    /// One read of `canvas->context.private`.
    fn is_private(&mut self, canvas: Self::Canvas) -> bool;
    /// `obs_context_data_remove_name(&canvas->context,
    /// &obs->data.canvases_mutex, &obs->data.named_canvases)`.
    fn remove_name(&mut self, canvas: Self::Canvas);
    /// The C's destruction log line.
    fn log_destroyed(&mut self, canvas: Self::Canvas);
    /// Waits for the reads of the canvas's size that no reference covers
    /// ([`crate::canvas_size_gate`]).
    fn wait_for_size_reads(&mut self);
    /// Whether this is the graphics or the audio thread, which call sources
    /// with `mixes_mutex` held.
    fn on_media_thread(&mut self) -> bool;
    /// Whether some thread, this one included, holds `mixes_mutex`.
    fn mixes_held(&mut self) -> bool;
    /// Has the destruction queue call [`destroy`]; false when it cannot.
    fn queue_destroy(&mut self, canvas: Self::Canvas) -> bool;
    /// `pthread_mutex_destroy(&canvas->sources_mutex)`.
    fn destroy_mutex(&mut self, canvas: Self::Canvas);
    /// `obs_view_free(&canvas->view)`.
    fn view_free(&mut self, canvas: Self::Canvas);

    // Video reset.

    /// `canvas_dosignal(canvas, "canvas_video_reset", "video_reset")`.
    fn signal_video_reset(&mut self, canvas: Self::Canvas);
    /// One read of `canvas->mix != NULL`.
    fn has_mix(&mut self, canvas: Self::Canvas) -> bool;

    // Save and load.

    /// `obs_data_create()`.
    fn data_create(&mut self) -> Option<Self::Data>;
    /// `obs_data_set_string(data, "name", canvas->context.name)`.
    fn save_name(&mut self, canvas: Self::Canvas, data: Self::Data);
    /// `obs_data_set_string(data, "uuid", canvas->context.uuid)`.
    fn save_uuid(&mut self, canvas: Self::Canvas, data: Self::Data);
    /// `obs_data_set_bool(data, "private", canvas->context.private)`.
    fn save_private(&mut self, canvas: Self::Canvas, data: Self::Data);
    /// `obs_data_set_int(data, "flags", canvas->flags)`.
    fn save_flags(&mut self, canvas: Self::Canvas, data: Self::Data);
    /// `obs_data_get_string(data, "name")`.
    fn load_name(&mut self, data: Self::Data) -> Self::Str;
    /// `obs_data_get_string(data, "uuid")`.
    fn load_uuid(&mut self, data: Self::Data) -> Self::Str;
    /// `obs_data_get_bool(data, "private")`.
    fn load_private(&mut self, data: Self::Data) -> bool;
    /// `obs_data_get_int(data, "flags")`.
    fn load_flags(&mut self, data: Self::Data) -> i64;

    // Constants the C creator had static.

    /// `MAIN_CANVAS_NAME`.
    fn main_name(&mut self) -> Self::Str;
    /// `MAIN_CANVAS_UUID`.
    fn main_uuid(&mut self) -> Self::Str;
    /// The NULL `const char *` a public constructor passes as the UUID.
    fn null_str(&mut self) -> Self::Str;
}

/// `obs_canvas_create_internal()`: flags, context, signals, mutex, view,
/// control, optional video info and mix, UUID, public name and signal, log.
pub fn create_internal<H: Host>(
    host: &mut H,
    name: H::Str,
    uuid: H::Str,
    info: Option<H::Info>,
    flags: u32,
    private: bool,
) -> Option<H::Canvas> {
    let canvas = host.allocate();
    host.set_flags(canvas, flags);

    if !host.context_init(canvas, name, uuid, private) {
        // obs_context_data_init() already freed the context.
        host.free(canvas);
        return None;
    }

    if !host.add_signals(canvas) {
        host.context_free(canvas);
        host.free(canvas);
        return None;
    }

    if !host.init_mutex(canvas) {
        host.context_free(canvas);
        host.free(canvas);
        return None;
    }

    host.view_init(canvas, crate::canvas_rules::main_view(flags));
    host.init_control(canvas);

    // A canvas can be created without a mix.
    if let Some(info) = info {
        host.store_info(canvas, info);
        host.create_mix(canvas);
    }

    host.insert_uuid(canvas);
    if crate::canvas_rules::is_public(private) {
        host.insert_name(canvas);
        host.signal_create(canvas);
    }

    host.log_created(canvas, private);

    Some(canvas)
}

/// `obs_create_main_canvas()`.
pub fn create_main<H: Host>(host: &mut H) -> Option<H::Canvas> {
    let flags = crate::canvas_rules::main_flags();
    let name = host.main_name();
    let uuid = host.main_uuid();
    create_internal(host, name, uuid, None, flags, false)
}

/// `obs_canvas_create()`.
pub fn create<H: Host>(
    host: &mut H,
    name: H::Str,
    info: Option<H::Info>,
    flags: u32,
) -> Option<H::Canvas> {
    // Prevent user from creating a MAIN or removed canvas.
    let flags = crate::canvas_rules::public_flags(flags);
    let uuid = host.null_str();
    create_internal(host, name, uuid, info, flags, false)
}

/// `obs_canvas_create_private()`.
pub fn create_private<H: Host>(
    host: &mut H,
    name: H::Str,
    info: Option<H::Info>,
    flags: u32,
) -> Option<H::Canvas> {
    // Prevent user from creating a MAIN or removed canvas.
    let flags = crate::canvas_rules::public_flags(flags);
    let uuid = host.null_str();
    create_internal(host, name, uuid, info, flags, true)
}

/// `obs_canvas_destroy()`.
pub fn destroy<H: Host>(host: &mut H, canvas: H::Canvas) {
    // Inside a render, or while the audio thread collects its sources, this
    // thread holds the mix list's mutex, which `remove_mix` needs, and the
    // canvas's own view may be the one in use (#7763). Another thread may be
    // the one that holds it; then the destroy only comes a little later.
    if host.on_media_thread()
        && host.has_mix(canvas)
        && host.mixes_held()
        && host.queue_destroy(canvas)
    {
        return;
    }

    host.signal_destroy(canvas);

    // Not `clear_mix`: that frees the mix at once, while outputs and encoders
    // still hold its `video_t` and an active texture encoder's GPU encode
    // thread still runs on it (#7707). The C freed it here.
    host.remove_mix(canvas);

    // Empty the list before releasing anything: a release can free a source
    // on the destruction task thread (#2038, #2049).
    //
    // The list's mutex keeps the sources alive for the walk: one that is
    // destroyed meanwhile has to leave the list first, which it can only do
    // under this mutex, or see that the walk took it out (#7744). The C had
    // no lock here and read sources freed since the last canvas reference
    // went.
    host.lock_sources(canvas);
    // Walk the whole list before releasing anything. Releasing a scene drops
    // its items, and the last reference to a listed group (or any source an
    // item alone kept) can be freed on the destruction task thread before
    // the walk reaches it, so no entry may be read after a release (#6439).
    let holds_scenes = crate::canvas_rules::holds_scenes(host.flags(canvas));
    let mut scenes = Vec::new();
    while let Some(current) = host.take_source(canvas) {
        // This canvas mutex is freed below; a source still in the list may
        // have a deferred destroy that waits on it (#2547).
        if host.source_waits_on_canvas(current, canvas) {
            host.source_wait_on_global(current);
        }

        // Canvases can hold strong refs to scene sources, release them below.
        if holds_scenes && host.source_is_scene(current) {
            scenes.push(current);
        }

        // Last: unless the canvas holds it, `current` can be freed from here on.
        host.source_unlisted(current);
    }
    host.unlock_sources(canvas);

    // Each collected scene still has this canvas's reference until its own
    // release, so no earlier release can have freed it.
    for scene in scenes {
        host.release_source(scene);
    }

    host.remove_uuid(canvas);
    if crate::canvas_rules::is_public(host.is_private(canvas)) {
        host.remove_name(canvas);
    }

    host.log_destroyed(canvas);

    // Freed from here on. The last reference is gone, so no new read starts.
    host.wait_for_size_reads();
    host.destroy_mutex(canvas);
    host.context_free(canvas);
    host.view_free(canvas);
    host.free(canvas);
}

/// `obs_canvas_reset_video_internal()`.
pub fn reset_video_internal<H: Host>(host: &mut H, canvas: H::Canvas, info: H::Info) -> bool {
    host.clear_mix(canvas);

    host.store_info(canvas, info);
    host.create_mix(canvas);

    host.signal_video_reset(canvas);

    host.has_mix(canvas)
}

/// `obs_save_canvas()`.
pub fn save<H: Host>(host: &mut H, canvas: H::Canvas) -> Option<H::Data> {
    if !crate::canvas_rules::saves(host.flags(canvas)) {
        return None;
    }

    let data = host.data_create()?;

    host.save_name(canvas, data);
    host.save_uuid(canvas, data);
    host.save_private(canvas, data);
    host.save_flags(canvas, data);

    Some(data)
}

/// `(uint32_t)value`: the low 32 bits of the saved `int64`, the C's
/// truncation before the mask (characterized, not endorsed).
fn truncate(value: i64) -> u32 {
    let [low, low_high, high_low, high, ..] = value.to_le_bytes();
    u32::from_le_bytes([low, low_high, high_low, high])
}

/// `obs_load_canvas()`.
pub fn load<H: Host>(host: &mut H, data: H::Data) -> Option<H::Canvas> {
    let name = host.load_name(data);
    let uuid = host.load_uuid(data);
    let private = host.load_private(data);
    let flags = truncate(host.load_flags(data));

    // Prevent user from creating a MAIN or removed canvas.
    let flags = crate::canvas_rules::public_flags(flags);
    create_internal(host, name, uuid, None, flags, private)
}
