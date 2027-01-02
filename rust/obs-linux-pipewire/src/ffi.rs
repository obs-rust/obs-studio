//! The C ABI of `plugins/linux-pipewire` in the hybrid build:
//! `pipewire-helpers.h`, `frame-pacing.h` and `reconnect-policy.h`.

use core::ffi::{CStr, c_char, c_int, c_long};
use core::ptr;

use crate::audio_clock::{self, Clock};
use crate::audio_format::{self, Buffers};
use crate::audio_layout::{self, Capture, Layout};
use crate::audio_settings::{self, Node, Nodes};
use crate::cursor::{self, Cursor};
use crate::format_params::{self, Param, Ranges, Request};
use crate::frame_layout::{self, Block, Frame, MAX_PLANES, Plane};
use crate::frame_pacing::{FRAME_NONE, FramePacer};
use crate::modifiers;
use crate::reconnect::{self, Step, StreamState};
use crate::video_view::{self, Rotation, Version, View};

/// `bool obs_pipewire_frame_layout(const struct obs_pipewire_frame *frame,
/// const struct obs_pipewire_block *blocks, uint32_t n_blocks,
/// struct obs_pipewire_plane planes[OBS_PIPEWIRE_MAX_PLANES])`.
///
/// `planes` changes only when it returns true. With a NULL argument it returns
/// false.
///
/// # Safety
///
/// Each pointer is NULL or valid: `frame` for a read, `blocks` for `n_blocks`
/// reads, `planes` for `MAX_PLANES` writes that overlap nothing else.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_frame_layout(
    frame: *const Frame,
    blocks: *const Block,
    n_blocks: u32,
    planes: *mut [Plane; MAX_PLANES],
) -> bool {
    if frame.is_null() || blocks.is_null() || planes.is_null() {
        return false;
    }
    // SAFETY: not NULL, and the caller guarantees both are valid.
    let (frame, blocks) = unsafe {
        (
            &*frame,
            core::slice::from_raw_parts(blocks, n_blocks as usize),
        )
    };
    let Some(found) = frame_layout::layout(frame, blocks) else {
        return false;
    };
    // SAFETY: not NULL, and the caller guarantees it is valid for the write.
    unsafe { planes.write(found) };
    true
}

/// `bool obs_pipewire_audio_capture_layout(const struct
/// obs_pipewire_audio_capture *capture, const struct obs_pipewire_block
/// *blocks, uint32_t n_blocks, struct obs_pipewire_audio_layout *layout)`.
///
/// `layout` changes only when it returns true. With a NULL argument it returns
/// false.
///
/// # Safety
///
/// Each pointer is NULL or valid: `capture` for a read, `blocks` for
/// `n_blocks` reads, `layout` for a write that overlaps nothing else.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_audio_capture_layout(
    capture: *const Capture,
    blocks: *const Block,
    n_blocks: u32,
    layout: *mut Layout,
) -> bool {
    if capture.is_null() || blocks.is_null() || layout.is_null() {
        return false;
    }
    // SAFETY: not NULL, and the caller guarantees both are valid.
    let (capture, blocks) = unsafe {
        (
            &*capture,
            core::slice::from_raw_parts(blocks, n_blocks as usize),
        )
    };
    let Some(found) = audio_layout::capture(capture, blocks) else {
        return false;
    };
    // SAFETY: not NULL, and the caller guarantees it is valid for the write.
    unsafe { layout.write(found) };
    true
}

/// `uint32_t obs_pipewire_audio_output_frames(uint32_t channels, uint32_t
/// quantum, uint64_t requested, const struct obs_pipewire_block *blocks,
/// uint32_t n_blocks)`.
///
/// With NULL `blocks` it returns 0.
///
/// # Safety
///
/// `blocks` is NULL or valid for `n_blocks` reads.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_audio_output_frames(
    channels: u32,
    quantum: u32,
    requested: u64,
    blocks: *const Block,
    n_blocks: u32,
) -> u32 {
    if blocks.is_null() {
        return 0;
    }
    // SAFETY: not NULL, and the caller guarantees it is valid.
    let blocks = unsafe { core::slice::from_raw_parts(blocks, n_blocks as usize) };
    audio_layout::output_frames(channels, quantum, requested, blocks)
}

/// `void obs_pipewire_audio_clock_batch(struct obs_pipewire_audio_clock
/// *clock, uint64_t end_ts)`.
///
/// # Safety
///
/// `clock` is valid, and nothing else accesses it during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_audio_clock_batch(clock: *mut Clock, end_ts: u64) {
    // SAFETY: this function's own contract.
    unsafe { &mut *clock }.batch(end_ts);
}

/// `uint64_t obs_pipewire_audio_clock_chunk(struct obs_pipewire_audio_clock
/// *clock, uint64_t remaining, uint32_t frames, uint32_t rate)`.
///
/// # Safety
///
/// As [`obs_pipewire_audio_clock_batch`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_audio_clock_chunk(
    clock: *mut Clock,
    remaining: u64,
    frames: u32,
    rate: u32,
) -> u64 {
    // SAFETY: this function's own contract.
    unsafe { &mut *clock }.chunk(remaining, frames, rate)
}

/// `uint32_t obs_pipewire_audio_consumer_channels(uint32_t configured, long
/// negotiated)`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_pipewire_audio_consumer_channels(configured: u32, negotiated: c_long) -> u32 {
    audio_clock::channels(configured, negotiated)
}

/// `uint32_t obs_pipewire_audio_speakers(uint32_t channels)`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_pipewire_audio_speakers(channels: u32) -> u32 {
    audio_clock::speakers(channels)
}

/// `uint32_t obs_pipewire_audio_quantum(int64_t raw)`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_pipewire_audio_quantum(raw: i64) -> u32 {
    audio_clock::quantum(raw)
}

/// `struct obs_pipewire_audio_capture obs_pipewire_audio_negotiated(uint32_t
/// configured, uint32_t format_channels, bool planar)`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_pipewire_audio_negotiated(
    configured: u32,
    format_channels: u32,
    planar: bool,
) -> Capture {
    audio_format::negotiated(configured, format_channels, planar)
}

/// `struct obs_pipewire_audio_buffers
/// obs_pipewire_audio_capture_buffers(uint32_t src_channels, bool planar)`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_pipewire_audio_capture_buffers(src_channels: u32, planar: bool) -> Buffers {
    audio_format::capture_buffers(src_channels, planar)
}

/// `struct obs_pipewire_audio_buffers
/// obs_pipewire_audio_output_buffers(uint32_t channels)`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_pipewire_audio_output_buffers(channels: u32) -> Buffers {
    audio_format::output_buffers(channels)
}

/// A NUL-terminated string, or `None` for NULL.
///
/// # Safety
///
/// `s` is NULL or a NUL-terminated string that lives for `'a`.
unsafe fn c_str<'a>(s: *const c_char) -> Option<&'a CStr> {
    // SAFETY: this function's own contract.
    (!s.is_null()).then(|| unsafe { CStr::from_ptr(s) })
}

/// `struct obs_pipewire_audio_nodes *obs_pipewire_audio_nodes_create(bool
/// for_output)`: freed with [`obs_pipewire_audio_nodes_destroy`].
#[unsafe(no_mangle)]
pub extern "C" fn obs_pipewire_audio_nodes_create(for_output: bool) -> *mut Nodes {
    Box::into_raw(Box::new(Nodes::new(for_output)))
}

/// `bool obs_pipewire_audio_nodes_add(struct obs_pipewire_audio_nodes *nodes,
/// const char *name, const char *description, const char *nick,
/// const char *media_class)`. With a NULL list it returns false.
///
/// # Safety
///
/// `nodes` is NULL or a list of [`obs_pipewire_audio_nodes_create`] that
/// nothing else uses during the call; each string is NULL or NUL-terminated.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_audio_nodes_add(
    nodes: *mut Nodes,
    name: *const c_char,
    description: *const c_char,
    nick: *const c_char,
    media_class: *const c_char,
) -> bool {
    // SAFETY: this function's own contract.
    let Some(nodes) = (unsafe { nodes.as_mut() }) else {
        return false;
    };
    // SAFETY: this function's own contract; the list copies the strings.
    unsafe {
        nodes.add(
            c_str(name),
            c_str(description),
            c_str(nick),
            c_str(media_class),
        )
    }
}

/// `size_t obs_pipewire_audio_nodes_count(const struct obs_pipewire_audio_nodes
/// *nodes)`: 0 for NULL.
///
/// # Safety
///
/// `nodes` is NULL or a live list of [`obs_pipewire_audio_nodes_create`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_audio_nodes_count(nodes: *const Nodes) -> usize {
    // SAFETY: this function's own contract.
    unsafe { nodes.as_ref() }.map_or(0, |n| n.items().len())
}

/// The entry `i` of `nodes`, `None` when there is none.
///
/// # Safety
///
/// `nodes` is NULL or a live list of [`obs_pipewire_audio_nodes_create`].
unsafe fn node<'a>(nodes: *const Nodes, i: usize) -> Option<&'a Node> {
    // SAFETY: this function's own contract.
    unsafe { nodes.as_ref() }.and_then(|n| n.items().get(i))
}

/// `const char *obs_pipewire_audio_nodes_id(const struct
/// obs_pipewire_audio_nodes *nodes, size_t i)`: NULL past the end. It lives
/// as long as the list.
///
/// # Safety
///
/// `nodes` is NULL or a live list of [`obs_pipewire_audio_nodes_create`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_audio_nodes_id(
    nodes: *const Nodes,
    i: usize,
) -> *const c_char {
    // SAFETY: this function's own contract.
    unsafe { node(nodes, i) }.map_or(ptr::null(), |n| n.id.as_ptr())
}

/// `const char *obs_pipewire_audio_nodes_label(const struct
/// obs_pipewire_audio_nodes *nodes, size_t i)`: NULL past the end. It lives
/// as long as the list.
///
/// # Safety
///
/// `nodes` is NULL or a live list of [`obs_pipewire_audio_nodes_create`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_audio_nodes_label(
    nodes: *const Nodes,
    i: usize,
) -> *const c_char {
    // SAFETY: this function's own contract.
    unsafe { node(nodes, i) }.map_or(ptr::null(), |n| n.label.as_ptr())
}

/// `void obs_pipewire_audio_nodes_destroy(struct obs_pipewire_audio_nodes
/// *nodes)`: NULL is ignored.
///
/// # Safety
///
/// `nodes` is NULL or a list of [`obs_pipewire_audio_nodes_create`] that is
/// not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_audio_nodes_destroy(nodes: *mut Nodes) {
    if !nodes.is_null() {
        // SAFETY: this function's own contract: it came from Box::into_raw.
        drop(unsafe { Box::from_raw(nodes) });
    }
}

/// `uint32_t obs_pipewire_audio_channels(int64_t raw)`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_pipewire_audio_channels(raw: i64) -> u32 {
    audio_settings::channels(raw)
}

/// `size_t obs_pipewire_audio_mix(int64_t raw)`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_pipewire_audio_mix(raw: i64) -> usize {
    audio_settings::mix(raw)
}

/// `void obs_pw_frame_pacer_init(struct obs_pw_frame_pacer *pacer)`.
///
/// # Safety
///
/// `pacer` is valid for a write; it may be uninitialised.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pw_frame_pacer_init(pacer: *mut FramePacer) {
    // SAFETY: this function's own contract.
    unsafe { pacer.write(FramePacer::new()) };
}

/// `uint64_t obs_pw_frame_pacer_push(struct obs_pw_frame_pacer *pacer,
/// uint64_t frame)`.
///
/// # Safety
///
/// `pacer` was initialised, and nothing else accesses it during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pw_frame_pacer_push(pacer: *mut FramePacer, frame: u64) -> u64 {
    // SAFETY: this function's own contract.
    unsafe { &mut *pacer }.push(frame)
}

/// `uint64_t obs_pw_frame_pacer_tick(struct obs_pw_frame_pacer *pacer,
/// uint64_t *released)`.
///
/// # Safety
///
/// As [`obs_pw_frame_pacer_push`]. `released` is valid for a write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pw_frame_pacer_tick(
    pacer: *mut FramePacer,
    released: *mut u64,
) -> u64 {
    // SAFETY: this function's own contract.
    let (shown, old) = unsafe { &mut *pacer }.tick();
    // SAFETY: this function's own contract.
    unsafe { released.write(old) };
    shown
}

/// `size_t obs_pw_frame_pacer_flush(struct obs_pw_frame_pacer *pacer,
/// uint64_t *released)`.
///
/// # Safety
///
/// As [`obs_pw_frame_pacer_push`]. `released` has room for
/// `OBS_PW_FRAME_PACER_MAX_FRAMES + 1` frames.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pw_frame_pacer_flush(
    pacer: *mut FramePacer,
    released: *mut u64,
) -> usize {
    // SAFETY: this function's own contract.
    let (frames, count) = unsafe { &mut *pacer }.flush();
    for (index, frame) in frames.into_iter().take(count).enumerate() {
        debug_assert_ne!(frame, FRAME_NONE);
        // SAFETY: `count` is at most the room the caller guarantees.
        unsafe { released.add(index).write(frame) };
    }
    count
}

/// `bool obs_pipewire_core_error_is_lost(bool *disconnected, uint32_t id,
/// int res)`.
///
/// # Safety
///
/// `disconnected` is valid for a read and a write that nothing else does
/// during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_core_error_is_lost(
    disconnected: *mut bool,
    id: u32,
    res: i32,
) -> bool {
    // SAFETY: this function's own contract.
    reconnect::core_error_is_lost(unsafe { &mut *disconnected }, id, res)
}

/// `bool obs_pipewire_stream_state_is_lost(bool *disconnected,
/// bool *streamed, bool replacing, enum pw_stream_state state)`.
///
/// # Safety
///
/// As [`obs_pipewire_core_error_is_lost`], for both pointers, which are
/// different.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_stream_state_is_lost(
    disconnected: *mut bool,
    streamed: *mut bool,
    replacing: bool,
    state: i32,
) -> bool {
    // SAFETY: this function's own contract.
    let (disconnected, streamed) = unsafe { (&mut *disconnected, &mut *streamed) };
    reconnect::stream_state_is_lost(disconnected, streamed, replacing, state)
}

/// `bool obs_pipewire_node_removed_is_lost(bool *disconnected,
/// uint32_t node, uint32_t removed_id)`.
///
/// # Safety
///
/// As [`obs_pipewire_core_error_is_lost`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_node_removed_is_lost(
    disconnected: *mut bool,
    node: u32,
    removed_id: u32,
) -> bool {
    // SAFETY: this function's own contract.
    reconnect::node_removed_is_lost(unsafe { &mut *disconnected }, node, removed_id)
}

/// `uint32_t obs_pipewire_reconnect_next_delay(uint32_t *attempts)`.
///
/// # Safety
///
/// `attempts` is valid for a read and a write that nothing else does during
/// the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_reconnect_next_delay(attempts: *mut u32) -> u32 {
    // SAFETY: this function's own contract.
    reconnect::next_delay(unsafe { &mut *attempts })
}

/// `enum obs_pipewire_reconnect_step
/// obs_pipewire_reconnect_attempt_failed(bool active, bool cancelled_by_user)`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_pipewire_reconnect_attempt_failed(
    active: bool,
    cancelled_by_user: bool,
) -> Step {
    reconnect::attempt_failed(active, cancelled_by_user)
}

/// `enum obs_pipewire_reconnect_stream_state
/// obs_pipewire_reconnect_check_stream(bool streamed, bool showing)`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_pipewire_reconnect_check_stream(
    streamed: bool,
    showing: bool,
) -> StreamState {
    reconnect::check_stream(streamed, showing)
}

/// `bool obs_pipewire_video_has_crop(const struct obs_pipewire_video_view
/// *view)`.
///
/// # Safety
///
/// `view` is valid for a read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_video_has_crop(view: *const View) -> bool {
    // SAFETY: this function's own contract.
    video_view::has_crop(unsafe { &*view })
}

/// `uint32_t obs_pipewire_video_width(const struct obs_pipewire_video_view
/// *view)`.
///
/// # Safety
///
/// As [`obs_pipewire_video_has_crop`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_video_width(view: *const View) -> u32 {
    // SAFETY: this function's own contract.
    video_view::width(unsafe { &*view })
}

/// `uint32_t obs_pipewire_video_height(const struct obs_pipewire_video_view
/// *view)`.
///
/// # Safety
///
/// As [`obs_pipewire_video_has_crop`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_video_height(view: *const View) -> u32 {
    // SAFETY: this function's own contract.
    video_view::height(unsafe { &*view })
}

/// `uint32_t obs_pipewire_video_flip(uint32_t transform)`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_pipewire_video_flip(transform: u32) -> u32 {
    video_view::flip(transform)
}

/// `struct obs_pipewire_video_rotation obs_pipewire_video_rotation(const
/// struct obs_pipewire_video_view *view)`.
///
/// # Safety
///
/// As [`obs_pipewire_video_has_crop`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_video_rotation(view: *const View) -> Rotation {
    // SAFETY: this function's own contract.
    video_view::rotation(unsafe { &*view })
}

/// `int obs_pipewire_video_colorspace(uint32_t matrix)`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_pipewire_video_colorspace(matrix: u32) -> c_int {
    video_view::colorspace(matrix)
}

/// `int obs_pipewire_video_range(uint32_t range)`.
#[unsafe(no_mangle)]
pub extern "C" fn obs_pipewire_video_range(range: u32) -> c_int {
    video_view::range(range)
}

/// `bool obs_pipewire_version_parse(const char *text, struct
/// obs_pipewire_version *version)`.
///
/// With a NULL `text` it returns false and leaves `version` as it is.
///
/// # Safety
///
/// `text` is NULL or a C string, and `version` is valid for a read and a
/// write that nothing else does during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_version_parse(
    text: *const c_char,
    version: *mut Version,
) -> bool {
    if text.is_null() {
        return false;
    }
    // SAFETY: not NULL, and the caller guarantees a C string.
    let text = unsafe { CStr::from_ptr(text) };
    // SAFETY: this function's own contract.
    video_view::parse_version(text.to_bytes(), unsafe { &mut *version })
}

/// `bool obs_pipewire_version_at_least(const struct obs_pipewire_version
/// *version, int major, int minor, int micro)`.
///
/// # Safety
///
/// `version` is valid for a read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_version_at_least(
    version: *const Version,
    major: c_int,
    minor: c_int,
    micro: c_int,
) -> bool {
    // SAFETY: this function's own contract.
    video_view::version_at_least(unsafe { &*version }, major, minor, micro)
}

/// `bool obs_pipewire_cursor_read(const void *meta, uint32_t size, struct
/// obs_pipewire_cursor *cursor)`.
///
/// # Safety
///
/// `meta` is `size` readable bytes (or `size` is 0), `cursor` valid for a
/// write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_cursor_read(
    meta: *const u8,
    size: u32,
    cursor: *mut Cursor,
) -> bool {
    let meta: &[u8] = if meta.is_null() || size == 0 {
        &[]
    } else {
        // SAFETY: this function's own contract.
        unsafe { core::slice::from_raw_parts(meta, size as usize) }
    };
    match cursor::read(meta) {
        Some(read) => {
            // SAFETY: this function's own contract.
            unsafe { cursor.write(read) };
            true
        }
        None => false,
    }
}

/// `uint32_t obs_pipewire_cursor_pitch(const struct obs_pipewire_cursor
/// *cursor, uint32_t bpp)`.
///
/// # Safety
///
/// `cursor` is valid for a read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_cursor_pitch(cursor: *const Cursor, bpp: u32) -> u32 {
    // SAFETY: this function's own contract.
    cursor::pitch(unsafe { &*cursor }, bpp)
}

/// `bool obs_pipewire_drm_format_available(uint32_t drm_format, const
/// uint32_t *drm_formats, size_t n_drm_formats)`.
///
/// # Safety
///
/// `drm_formats` is `n_drm_formats` readable values (or `n_drm_formats` is
/// 0).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_drm_format_available(
    drm_format: u32,
    drm_formats: *const u32,
    n_drm_formats: usize,
) -> bool {
    let formats: &[u32] = if drm_formats.is_null() || n_drm_formats == 0 {
        &[]
    } else {
        // SAFETY: this function's own contract.
        unsafe { core::slice::from_raw_parts(drm_formats, n_drm_formats) }
    };
    modifiers::drm_format_available(drm_format, formats)
}

/// `size_t obs_pipewire_modifiers_remove(uint64_t *modifiers, size_t
/// n_modifiers, uint64_t modifier, const struct obs_pipewire_version
/// *server_version)`.
///
/// # Safety
///
/// `modifiers` is `n_modifiers` values valid for reads and writes (or
/// `n_modifiers` is 0), `server_version` valid for a read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_modifiers_remove(
    modifiers: *mut u64,
    n_modifiers: usize,
    modifier: u64,
    server_version: *const Version,
) -> usize {
    let list: &mut [u64] = if modifiers.is_null() || n_modifiers == 0 {
        &mut []
    } else {
        // SAFETY: this function's own contract.
        unsafe { core::slice::from_raw_parts_mut(modifiers, n_modifiers) }
    };
    // SAFETY: this function's own contract.
    modifiers::remove(list, modifier, unsafe { &*server_version })
}

/// `struct obs_pipewire_format_ranges obs_pipewire_format_ranges(const
/// struct obs_pipewire_format_request *request)`.
///
/// # Safety
///
/// `request` is valid for a read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_format_ranges(request: *const Request) -> Ranges {
    // SAFETY: this function's own contract.
    format_params::ranges(unsafe { &*request })
}

/// `uint32_t obs_pipewire_format_params(const size_t *modifier_counts,
/// uint32_t n_formats, const struct obs_pipewire_version *server, struct
/// obs_pipewire_format_param *params, size_t *size)`.
///
/// # Safety
///
/// `modifier_counts` is `n_formats` values valid for reads (or `n_formats`
/// is 0), `server` and `size` valid for a read and a write, and `params`
/// valid for `2 * n_formats` writes; none overlaps another.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_pipewire_format_params(
    modifier_counts: *const usize,
    n_formats: u32,
    server: *const Version,
    params: *mut Param,
    size: *mut usize,
) -> u32 {
    let counts: &[usize] = if modifier_counts.is_null() || n_formats == 0 {
        &[]
    } else {
        // SAFETY: this function's own contract.
        unsafe { core::slice::from_raw_parts(modifier_counts, n_formats as usize) }
    };
    // SAFETY: this function's own contract.
    let list = format_params::params(counts, unsafe { &*server });
    let mut bytes = 0usize;
    for (i, param) in list.iter().enumerate() {
        let modifiers = if param.modifiers {
            counts[param.format as usize]
        } else {
            0
        };
        bytes = bytes.saturating_add(format_params::pod_size(modifiers));
        // SAFETY: there are at most 2 * n_formats params, which `params`
        // has room for.
        unsafe { params.add(i).write(*param) };
    }
    // SAFETY: this function's own contract.
    unsafe { size.write(bytes) };
    u32::try_from(list.len()).unwrap_or(u32::MAX)
}
