//! `obs_output_output_caption_text2()` (EXPORT, #6910) over the real private
//! C steps of the live `libobs/obs-output-caption-text2-fields.c.h`: the
//! NULL check and its diagnostic, `active()`, the text log, the caption
//! track slots, their mutexes and the queue's nodes. The pages come from
//! [`obs_output_caption_text_page`], already Rust. The order is the safe
//! core's ([`crate::output_caption_text2::caption_text2`]).
//!
//! One intentional difference, where the C crashes: an active output given
//! a NULL text. The C logs it, queues one empty page on the first track and
//! then reads the text through the NULL pointer. Here the cut ends where
//! that read would be, so each track gets the one empty page.
use crate::ffi::output_caption_text::obs_output_caption_text_page;
use crate::output_caption_text2::{CaptionText2Fields, PAGE_BUFFER, caption_text2};
use core::ffi::{c_char, c_void};
use core::ptr::NonNull;

/// `struct obs_output`, opaque here.
type Output = c_void;
/// `struct caption_track_data`, opaque here.
type TrackData = c_void;
/// `struct caption_text`, opaque here.
type CaptionText = c_void;

unsafe extern "C" {
    fn obs_output_caption_text2_valid(output: *const Output) -> bool;
    fn obs_output_caption_text2_active(output: *const Output) -> bool;
    fn obs_output_caption_text2_log(text: *const c_char);
    fn obs_output_caption_text2_track(output: *mut Output, idx: usize) -> *mut TrackData;
    fn obs_output_caption_text2_lock(ctrack: *mut TrackData);
    fn obs_output_caption_text2_unlock(ctrack: *mut TrackData);
    fn obs_output_caption_text2_new_node(
        text: *const c_char,
        bytes: usize,
        display_duration: f64,
    ) -> *mut CaptionText;
    fn obs_output_caption_text2_head(ctrack: *const TrackData) -> *mut CaptionText;
    fn obs_output_caption_text2_tail(ctrack: *const TrackData) -> *mut CaptionText;
    fn obs_output_caption_text2_set_head(ctrack: *mut TrackData, node: *mut CaptionText);
    fn obs_output_caption_text2_link(tail: *mut CaptionText, node: *mut CaptionText);
    fn obs_output_caption_text2_set_tail(ctrack: *mut TrackData, node: *mut CaptionText);
}

/// A caption track the output holds.
#[derive(Clone, Copy)]
pub struct Track(NonNull<TrackData>);

/// A node of a track's queue.
#[derive(Clone, Copy)]
pub struct Node(NonNull<CaptionText>);

/// The caller's output (possibly NULL) and text, and the cursor into it.
struct Live {
    output: *mut Output,
    text: *const c_char,
    cursor: *const c_char,
}

// SAFETY (every method): the caller's contract. The output is NULL (only
// `valid()` sees it then) or live for the call; its tracks stay set and
// live for the call, as for the C. The text is read only while the output
// is active, and must then be NULL or NUL-terminated. Nodes and tracks come
// from the adapters themselves.
impl CaptionText2Fields for Live {
    type Track = Track;
    type Node = Node;

    fn valid(&mut self) -> bool {
        // SAFETY: see the impl; the adapter handles NULL.
        unsafe { obs_output_caption_text2_valid(self.output) }
    }
    fn active(&mut self) -> bool {
        // SAFETY: see the impl; asked only after `valid()`.
        unsafe { obs_output_caption_text2_active(self.output) }
    }
    fn log_text(&mut self) {
        // SAFETY: see the impl; the text pointer goes to the log unchanged,
        // as the C passes it.
        unsafe { obs_output_caption_text2_log(self.text) }
    }
    fn track(&mut self, idx: usize) -> Option<Track> {
        // SAFETY: see the impl; `idx` is below MAX_OUTPUT_VIDEO_ENCODERS.
        NonNull::new(unsafe { obs_output_caption_text2_track(self.output, idx) }).map(Track)
    }
    fn lock(&mut self, track: Track) {
        // SAFETY: see the impl.
        unsafe { obs_output_caption_text2_lock(track.0.as_ptr()) }
    }
    fn unlock(&mut self, track: Track) {
        // SAFETY: see the impl; locked by `lock()` on this thread.
        unsafe { obs_output_caption_text2_unlock(track.0.as_ptr()) }
    }
    fn rewind(&mut self) {
        self.cursor = self.text;
    }
    fn page(&mut self, page: &mut [u8; PAGE_BUFFER]) -> usize {
        // SAFETY: the cursor is NULL or inside the caller's NUL-terminated
        // text (the page function moves it within the string; it returns 0
        // for NULL), and `page` holds CAPTION_PAGE_BYTES + 1 bytes.
        unsafe {
            obs_output_caption_text_page(&raw mut self.cursor, page.as_mut_ptr().cast::<c_char>())
        }
    }
    fn more(&mut self) -> bool {
        // SAFETY: a cursor that is not NULL points into the caller's
        // NUL-terminated text, at worst at its NUL.
        !self.cursor.is_null() && unsafe { *self.cursor } != 0
    }
    fn new_node(&mut self, page: &[u8], display_duration: f64) -> Node {
        // SAFETY: `page` is live for the call; the adapter copies its bytes.
        let node = unsafe {
            obs_output_caption_text2_new_node(
                page.as_ptr().cast::<c_char>(),
                page.len(),
                display_duration,
            )
        };
        // bzalloc never returns NULL: it aborts when out of memory.
        Node(NonNull::new(node).unwrap_or_else(|| std::process::abort()))
    }
    fn head(&mut self, track: Track) -> Option<Node> {
        // SAFETY: see the impl; the track's mutex is held.
        NonNull::new(unsafe { obs_output_caption_text2_head(track.0.as_ptr()) }).map(Node)
    }
    fn tail(&mut self, track: Track) -> Option<Node> {
        // SAFETY: see the impl; the track's mutex is held.
        NonNull::new(unsafe { obs_output_caption_text2_tail(track.0.as_ptr()) }).map(Node)
    }
    fn set_head(&mut self, track: Track, node: Node) {
        // SAFETY: see the impl; the track's mutex is held.
        unsafe { obs_output_caption_text2_set_head(track.0.as_ptr(), node.0.as_ptr()) }
    }
    fn link(&mut self, tail: Node, node: Node) {
        // SAFETY: see the impl; `tail` is the queue's live tail, under its
        // track's mutex.
        unsafe { obs_output_caption_text2_link(tail.0.as_ptr(), node.0.as_ptr()) }
    }
    fn set_tail(&mut self, track: Track, node: Node) {
        // SAFETY: see the impl; the track's mutex is held.
        unsafe { obs_output_caption_text2_set_tail(track.0.as_ptr(), node.0.as_ptr()) }
    }
}

/// The body of `obs_output_output_caption_text2()`, Rust-mangled so the
/// Tier 3 test can run it beside the C original.
///
/// # Safety
/// As for the C function: `output` is NULL or a live output whose caption
/// tracks are NULL or live; while the output is active, `text` is NULL or a
/// NUL-terminated string.
pub unsafe extern "C" fn caption_text2_bridge(
    output: *mut c_void,
    text: *const c_char,
    display_duration: f64,
) {
    caption_text2(
        &mut Live {
            output,
            text,
            cursor: text,
        },
        display_duration,
    );
}

/// `EXPORT void obs_output_output_caption_text2(obs_output_t *output, const
/// char *text, double display_duration)`.
///
/// # Safety
/// As [`caption_text2_bridge`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_output_caption_text2(
    output: *mut c_void,
    text: *const c_char,
    display_duration: f64,
) {
    // SAFETY: the caller's contract, passed on.
    unsafe { caption_text2_bridge(output, text, display_duration) }
}
