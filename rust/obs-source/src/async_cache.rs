//! Safe core of `libobs/obs-source-async-cache.c.h`: the async frame cache
//! every frame an async source outputs goes through. `cache_video()` and
//! `free_async_cache()` are declared in `obs-internal.h` without `EXPORT`;
//! `obs_source_output_video_internal()` calls both.
//!
//! - [`cache_video`]: under `async_mutex`, [`crate::frame_copy::cache_step`]
//!   with `async_frames.num`, the cache's key (`async_cache_width`,
//!   `async_cache_height`, the convert type of `async_cache_format`,
//!   `async_cache_full_range` and `async_cache_trc`) and the frame's key
//!   (its size and convert type, [`crate::conversion_plan::convert_type`],
//!   which is `get_convert_type()`). `Overflow`: [`free_async_cache`],
//!   unlock, NULL. `Reset`: [`free_async_cache`], then the frame's width
//!   and height. Then the frame's format, full range and trc are stored;
//!   the first unused cache entry is taken (its frame gets the format and
//!   loses `prev_frame`, the entry is used with count 0); [`clean_cache`];
//!   with no entry taken, a frame of the format and the frame's size is
//!   created, given `refs = 1` and pushed as a used entry with count 0. The
//!   frame gets one more reference, the mutex is unlocked, and
//!   `obs_source_frame_copy()` copies the frame into it outside the lock.
//! - [`clean_cache`]: from the last entry to the first,
//!   [`crate::frame_copy::clean`] of its used flag and count; a counted
//!   entry stores its count, and one that reached the limit has its frame
//!   destroyed and is erased.
//! - [`free_async_cache`]: every entry's frame loses one reference and is
//!   destroyed at 0 (`obs_source_frame_decref()`), the cache and the frame
//!   queue are emptied, and `cur_async_frame` and `prev_async_frame` are
//!   NULL.
//!
//! The C's loops over the cache read `async_cache.num` again before each
//! entry (`clean_cache()` once, before the first); so does this. Every
//! decision is [`crate::frame_copy`] and [`crate::conversion_plan`]. The
//! fields, the mutex, the cache array, the queue, the refs and the frame
//! calls (`obs_source_frame_create()`, `obs_source_frame_destroy()`,
//! `obs_source_frame_copy()`) stay C, reached through the [`Host`] trait one
//! access at a time.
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

use core::ffi::c_long;

use crate::conversion_plan;
use crate::frame_copy::{self, CacheAge, CacheStep, Key};

/// The source's fields, `async_mutex`, the cache array, the frame queue,
/// the references and the frame calls of the cache, in the C's terms.
pub trait Host {
    /// A live, non-null source.
    type Source: Copy;
    /// A non-null `struct obs_source_frame *`.
    type Frame: Copy;

    /// `pthread_mutex_lock(&source->async_mutex)`.
    fn lock(&self, source: Self::Source);
    /// `pthread_mutex_unlock(&source->async_mutex)`.
    fn unlock(&self, source: Self::Source);
    /// `source->async_frames.num`.
    fn queued(&self, source: Self::Source) -> usize;
    /// `obs_source_async_count_received(source, refused)`: the source
    /// profiler's queue counters (#5992). Nothing by default.
    fn count_received(&self, _source: Self::Source, _refused: bool) {}

    /// `source->async_cache_width`.
    fn cache_width(&self, source: Self::Source) -> u32;
    /// `source->async_cache_height`.
    fn cache_height(&self, source: Self::Source) -> u32;
    /// `source->async_cache_format` (an `enum video_format` value).
    fn cache_format(&self, source: Self::Source) -> i32;
    /// `source->async_cache_full_range`.
    fn cache_full_range(&self, source: Self::Source) -> bool;
    /// `source->async_cache_trc`.
    fn cache_trc(&self, source: Self::Source) -> u8;
    /// `source->async_cache_width = width`.
    fn set_cache_width(&self, source: Self::Source, width: u32);
    /// `source->async_cache_height = height`.
    fn set_cache_height(&self, source: Self::Source, height: u32);
    /// `source->async_cache_format = format`.
    fn set_cache_format(&self, source: Self::Source, format: i32);
    /// `source->async_cache_full_range = full_range`.
    fn set_cache_full_range(&self, source: Self::Source, full_range: bool);
    /// `source->async_cache_trc = trc`.
    fn set_cache_trc(&self, source: Self::Source, trc: u8);

    /// `frame->width`.
    fn width(&self, frame: Self::Frame) -> u32;
    /// `frame->height`.
    fn height(&self, frame: Self::Frame) -> u32;
    /// `frame->format`.
    fn format(&self, frame: Self::Frame) -> i32;
    /// `frame->full_range`.
    fn full_range(&self, frame: Self::Frame) -> bool;
    /// `frame->trc`.
    fn trc(&self, frame: Self::Frame) -> u8;
    /// `frame->format = format`.
    fn set_format(&self, frame: Self::Frame, format: i32);
    /// `frame->prev_frame = false`.
    fn clear_prev_frame(&self, frame: Self::Frame);
    /// `frame->refs = refs`.
    fn set_refs(&self, frame: Self::Frame, refs: c_long);
    /// `os_atomic_inc_long(&frame->refs)` (the result is not looked at).
    fn add_ref(&self, frame: Self::Frame);
    /// `os_atomic_dec_long(&frame->refs)`: the count left.
    fn drop_ref(&self, frame: Self::Frame) -> c_long;

    /// `source->async_cache.num`.
    fn cache_len(&self, source: Self::Source) -> usize;
    /// `source->async_cache.array[index].frame`, `index` below the count
    /// read before.
    fn entry_frame(&self, source: Self::Source, index: usize) -> Self::Frame;
    /// `source->async_cache.array[index].used`.
    fn entry_used(&self, source: Self::Source, index: usize) -> bool;
    /// `source->async_cache.array[index].used = used`.
    fn set_entry_used(&self, source: Self::Source, index: usize, used: bool);
    /// `source->async_cache.array[index].unused_count`.
    fn entry_unused_count(&self, source: Self::Source, index: usize) -> c_long;
    /// `source->async_cache.array[index].unused_count = count`.
    fn set_entry_unused_count(&self, source: Self::Source, index: usize, count: c_long);
    /// `da_erase(source->async_cache, index)`.
    fn erase_entry(&self, source: Self::Source, index: usize);
    /// `da_push_back(source->async_cache, &new_af)` of an entry holding
    /// `frame`, used, with count 0.
    fn push_entry(&self, source: Self::Source, frame: Self::Frame);
    /// `da_resize(source->async_cache, 0)`.
    fn clear_cache(&self, source: Self::Source);
    /// `da_resize(source->async_frames, 0)`.
    fn clear_queue(&self, source: Self::Source);
    /// `source->cur_async_frame = NULL`.
    fn clear_cur_async_frame(&self, source: Self::Source);
    /// `source->prev_async_frame = NULL`.
    fn clear_prev_async_frame(&self, source: Self::Source);

    /// `obs_source_frame_create(format, width, height)`.
    fn create(&self, format: i32, width: u32, height: u32) -> Self::Frame;
    /// `obs_source_frame_destroy(frame)`.
    fn destroy(&self, frame: Self::Frame);
    /// `obs_source_frame_copy(dst, src)`.
    fn copy(&self, dst: Self::Frame, src: Self::Frame);
}

/// `get_convert_type()` as the `int` the key holds.
fn convert_type(format: i32, full_range: bool, trc: u8) -> i32 {
    conversion_plan::convert_type(format, full_range, trc).to_c()
}

/// `async_cache_key(source)`.
fn cache_key<H: Host>(host: &H, source: H::Source) -> Key {
    let width = host.cache_width(source);
    let height = host.cache_height(source);
    let format = host.cache_format(source);
    let full_range = host.cache_full_range(source);
    let trc = host.cache_trc(source);
    Key {
        width,
        height,
        convert_type: convert_type(format, full_range, trc),
    }
}

/// `async_frame_key(frame)`.
fn frame_key<H: Host>(host: &H, frame: H::Frame) -> Key {
    let width = host.width(frame);
    let height = host.height(frame);
    let format = host.format(frame);
    let full_range = host.full_range(frame);
    let trc = host.trc(frame);
    Key {
        width,
        height,
        convert_type: convert_type(format, full_range, trc),
    }
}

/// `free_async_cache(source)`.
pub fn free_async_cache<H: Host>(host: &H, source: H::Source) {
    let mut index = 0_usize;
    while index < host.cache_len(source) {
        // obs_source_frame_decref()
        let frame = host.entry_frame(source, index);
        if host.drop_ref(frame) == 0 {
            host.destroy(frame);
        }
        index = index.wrapping_add(1);
    }

    host.clear_cache(source);
    host.clear_queue(source);
    host.clear_cur_async_frame(source);
    host.clear_prev_async_frame(source);
}

/// `clean_cache(source)`, with `async_mutex` held.
pub fn clean_cache<H: Host>(host: &H, source: H::Source) {
    let mut index = host.cache_len(source);
    while let Some(entry) = index.checked_sub(1) {
        let used = host.entry_used(source, entry);
        let unused_count = host.entry_unused_count(source, entry);
        match frame_copy::clean(used, unused_count) {
            CacheAge::InUse => {}
            CacheAge::Counted(count) => host.set_entry_unused_count(source, entry, count),
            CacheAge::Drop(count) => {
                host.set_entry_unused_count(source, entry, count);
                host.destroy(host.entry_frame(source, entry));
                host.erase_entry(source, entry);
            }
        }
        index = entry;
    }
}

/// `cache_video(source, frame)`: the cached copy with one more reference,
/// or `None` (NULL) when the queue is full.
pub fn cache_video<H: Host>(host: &H, source: H::Source, frame: H::Frame) -> Option<H::Frame> {
    host.lock(source);

    let queued = host.queued(source);
    let cache = cache_key(host, source);
    let key = frame_key(host, frame);
    let step = frame_copy::cache_step(queued, cache, key);
    host.count_received(source, step == CacheStep::Overflow);

    if step == CacheStep::Overflow {
        free_async_cache(host, source);
        host.unlock(source);
        return None;
    }

    if step == CacheStep::Reset {
        free_async_cache(host, source);
        host.set_cache_width(source, host.width(frame));
        host.set_cache_height(source, host.height(frame));
    }

    let format = host.format(frame);
    host.set_cache_format(source, format);
    host.set_cache_full_range(source, host.full_range(frame));
    host.set_cache_trc(source, host.trc(frame));

    let mut new_frame = None;
    let mut index = 0_usize;
    while index < host.cache_len(source) {
        if !host.entry_used(source, index) {
            let reused = host.entry_frame(source, index);
            host.set_format(reused, format);
            host.clear_prev_frame(reused);
            host.set_entry_used(source, index, true);
            host.set_entry_unused_count(source, index, 0);
            new_frame = Some(reused);
            break;
        }
        index = index.wrapping_add(1);
    }

    clean_cache(host, source);

    let new_frame = match new_frame {
        Some(reused) => reused,
        None => {
            let width = host.width(frame);
            let height = host.height(frame);
            let made = host.create(format, width, height);
            host.set_refs(made, 1);
            host.push_entry(source, made);
            made
        }
    };

    host.add_ref(new_frame);

    host.unlock(source);

    host.copy(new_frame, frame);

    Some(new_frame)
}
