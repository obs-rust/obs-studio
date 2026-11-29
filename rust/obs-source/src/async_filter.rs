//! Safe core of `libobs/obs-source-async-filter.c.h`: the walk of an async
//! source's filters over a frame and an audio packet, the hidden
//! `filter_async_video()` and `filter_async_audio()`.
//!
//! - [`filter_async_video`]: `filter_mutex` locked, then the filters from
//!   the last in the array to the first (`filters.num` read once, the array
//!   entry once per filter). A disabled filter is skipped. A filter with
//!   `context.data` and `info.filter_video` (in that order; the callback is
//!   not looked at without data) gets what the one before returned, and a
//!   NULL stops the walk. Then the unlock, and the last result, NULL
//!   included.
//! - [`filter_async_audio`]: the same walk with `info.filter_audio`; a NULL
//!   returns at once. It takes no lock: its callers hold `filter_mutex`.
//!
//! The filter list, the fields, the mutex and the callbacks stay C, reached
//! through the [`Host`] trait one access at a time.
//!
//! No intentional differences from C.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

/// The source's filter list, the filters' fields and their callbacks, in
/// the C's terms.
pub trait Host {
    /// A live, non-null source.
    type Source: Copy;
    /// One of its filters, `source->filters.array[index]`.
    type Filter: Copy;
    /// A non-null `struct obs_source_frame *`.
    type Frame: Copy;
    /// A non-null `struct obs_audio_data *`.
    type Audio: Copy;
    /// `pthread_mutex_lock(&source->filter_mutex)`.
    fn lock_filters(&self, source: Self::Source);
    /// `pthread_mutex_unlock(&source->filter_mutex)`.
    fn unlock_filters(&self, source: Self::Source);
    /// `source->filters.num`.
    fn filter_count(&self, source: Self::Source) -> usize;
    /// `source->filters.array[index]`, `index` below the count read before.
    fn filter(&self, source: Self::Source, index: usize) -> Self::Filter;
    /// `filter->enabled`.
    fn enabled(&self, filter: Self::Filter) -> bool;
    /// `filter->context.data != NULL`.
    fn has_data(&self, filter: Self::Filter) -> bool;
    /// `filter->info.filter_video != NULL`.
    fn has_filter_video(&self, filter: Self::Filter) -> bool;
    /// `filter->info.filter_audio != NULL`.
    fn has_filter_audio(&self, filter: Self::Filter) -> bool;
    /// `filter->info.filter_video(filter->context.data, frame)`; `None` is
    /// NULL.
    fn filter_video(&self, filter: Self::Filter, frame: Option<Self::Frame>)
    -> Option<Self::Frame>;
    /// `filter->info.filter_audio(filter->context.data, audio)`; `None` is
    /// NULL.
    fn filter_audio(&self, filter: Self::Filter, audio: Option<Self::Audio>)
    -> Option<Self::Audio>;
}

/// `filter_async_video(source, frame)`.
pub fn filter_async_video<H: Host>(
    host: &H,
    source: H::Source,
    frame: Option<H::Frame>,
) -> Option<H::Frame> {
    let mut frame = frame;
    host.lock_filters(source);
    let mut i = host.filter_count(source);
    while let Some(index) = i.checked_sub(1) {
        i = index;
        let filter = host.filter(source, index);
        if !host.enabled(filter) {
            continue;
        }
        if host.has_data(filter) && host.has_filter_video(filter) {
            frame = host.filter_video(filter, frame);
            if frame.is_none() {
                break;
            }
        }
    }
    host.unlock_filters(source);
    frame
}

/// `filter_async_audio(source, audio)`; the caller holds `filter_mutex`.
pub fn filter_async_audio<H: Host>(
    host: &H,
    source: H::Source,
    audio: Option<H::Audio>,
) -> Option<H::Audio> {
    let mut audio = audio;
    let mut i = host.filter_count(source);
    while let Some(index) = i.checked_sub(1) {
        i = index;
        let filter = host.filter(source, index);
        if !host.enabled(filter) {
            continue;
        }
        if host.has_data(filter) && host.has_filter_audio(filter) {
            // A NULL returns at once.
            audio = Some(host.filter_audio(filter, audio)?);
        }
    }
    audio
}
