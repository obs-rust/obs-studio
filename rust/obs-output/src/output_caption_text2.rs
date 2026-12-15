//! `obs_output_output_caption_text2()`
//! (`libobs/obs-output-caption-text2.c.h`, #6910): the public call that
//! queues caption text on every caption track of an output, each page shown
//! for the caller's duration.
//!
//! - A NULL output logs `obs_output_valid()`'s diagnostic and stops.
//! - An inactive output stops without a log; the text is not read.
//! - Otherwise the text is logged once at debug level. Then, for each caption
//!   track slot below [`MAX_OUTPUT_VIDEO_ENCODERS`] that holds a track, in
//!   slot order, under that track's mutex: the text is cut into pages from
//!   its start (`obs_output_caption_text_page()`, [`crate::caption_text`]),
//!   and each page becomes one node at the end of the track's queue, with
//!   the caller's duration. A page with no bytes is queued only when it is
//!   the first of the text, so an empty text still queues one empty page but
//!   trailing whitespace queues none. Cutting stops when the text runs out.
//!
//! Each step goes through [`CaptionText2Fields`], in the C's order. A node
//! is linked the way `caption_text_new()` links it: as the head when the
//! queue has none, else after the current tail; it then becomes the tail.
//! The nodes themselves stay C allocations, freed by `add_caption()` and
//! `destroy_caption_track()`.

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

pub use crate::output_slots::MAX_OUTPUT_VIDEO_ENCODERS;

/// `CAPTION_PAGE_BYTES + 1`: one page and its NUL, the buffer
/// `obs_output_caption_text_page()` writes.
pub const PAGE_BUFFER: usize = crate::caption_text::PAGE_BYTES + 1;

/// The steps of `obs_output_output_caption_text2()` on one call, each
/// method one step.
pub trait CaptionText2Fields {
    /// A caption track (`struct caption_track_data *`, never NULL).
    type Track: Copy;
    /// A queued node (`struct caption_text *`, never NULL).
    type Node: Copy;

    /// `obs_output_valid(output, "obs_output_output_caption_text2")`: false
    /// (after its diagnostic) for a NULL output.
    fn valid(&mut self) -> bool;
    /// `active(output)`.
    fn active(&mut self) -> bool;
    /// `blog(LOG_DEBUG, "Caption text: %s", text)`.
    fn log_text(&mut self);
    /// `output->caption_tracks[idx]`, `None` when NULL.
    fn track(&mut self, idx: usize) -> Option<Self::Track>;
    /// `pthread_mutex_lock(&track->caption_mutex)`.
    fn lock(&mut self, track: Self::Track);
    /// `pthread_mutex_unlock(&track->caption_mutex)`.
    fn unlock(&mut self, track: Self::Track);
    /// `cursor = text`.
    fn rewind(&mut self);
    /// `obs_output_caption_text_page(&cursor, page)`: writes the next page
    /// and its NUL into `page` ([`PAGE_BUFFER`] bytes), moves the cursor
    /// past it and returns the page's length.
    fn page(&mut self, page: &mut [u8; PAGE_BUFFER]) -> usize;
    /// `*cursor != '\0'`: text is left to cut.
    fn more(&mut self) -> bool;
    /// A new node holding `page` and `display_duration`, not yet linked
    /// (`caption_text_new()`'s allocation and copy).
    fn new_node(&mut self, page: &[u8], display_duration: f64) -> Self::Node;
    /// `track->caption_head`.
    fn head(&mut self, track: Self::Track) -> Option<Self::Node>;
    /// `track->caption_tail`.
    fn tail(&mut self, track: Self::Track) -> Option<Self::Node>;
    /// `track->caption_head = node`.
    fn set_head(&mut self, track: Self::Track, node: Self::Node);
    /// `tail->next = node`.
    fn link(&mut self, tail: Self::Node, node: Self::Node);
    /// `track->caption_tail = node`.
    fn set_tail(&mut self, track: Self::Track, node: Self::Node);
}

/// `obs_output_output_caption_text2(output, text, display_duration)`.
pub fn caption_text2<F: CaptionText2Fields + ?Sized>(f: &mut F, display_duration: f64) {
    if !f.valid() || !f.active() {
        return;
    }

    f.log_text();

    let mut page = [0u8; PAGE_BUFFER];
    for idx in 0..MAX_OUTPUT_VIDEO_ENCODERS {
        let Some(track) = f.track(idx) else {
            continue;
        };
        f.lock(track);
        f.rewind();

        let mut queued = false;
        loop {
            let bytes = f.page(&mut page);

            // The old empty-text behavior: one empty page, but none for
            // trailing whitespace or invalid bytes after a page.
            if bytes != 0 || !queued {
                let text = page.get(..bytes).unwrap_or_default();
                let node = f.new_node(text, display_duration);
                // caption_text_new(): the head when the queue has none,
                // else after the tail.
                if f.head(track).is_none() {
                    f.set_head(track, node);
                } else if let Some(tail) = f.tail(track) {
                    f.link(tail, node);
                }
                f.set_tail(track, node);
                queued = true;
            }

            if !f.more() {
                break;
            }
        }

        f.unlock(track);
    }
}
