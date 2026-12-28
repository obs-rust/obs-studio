//! obs-source: the life of one async video frame (#7690): `cache_video()`,
//! the queue, the tick, `obs_source_get_frame()` and
//! `obs_source_release_frame()`, for a source whose cache is warm. The queue
//! and the tick are the same C on both sides; the other three are the Rust
//! exports over the owner of the frames, or the original C. A 2x2 frame
//! shows the bookkeeping alone, and a 1920x1080 NV12 frame what a real
//! source pays. The Rust side also reads the oracle's hook pointer on each
//! adapter call, which libobs does not have.

use super::pair;

use criterion::Criterion;
use obs_source::conversion_plan::{video_format as vf, video_trc};
use obs_source::ffi::source_async_cache as cache;
use obs_source::ffi::source_frame_copy_data::obs_source_frame;
use obs_source::ffi::source_get_release_frame as frames;
use std::ffi::c_void;

type Cache = unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void;
type Get = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type Release = unsafe extern "C" fn(*mut c_void, *mut c_void);

unsafe extern "C" {
    fn oracle_afr_source_new() -> *mut c_void;
    fn oracle_afr_source_free(source: *mut c_void);
    fn oracle_afr_queue(source: *mut c_void, made: *mut c_void);
    fn oracle_afr_tick(source: *mut c_void);
    fn oracle_afr_cache_video(source: *mut c_void, frame: *const c_void) -> *mut c_void;
    fn oracle_afr_free_async_cache(source: *mut c_void);
    fn oracle_afr_get_frame(source: *mut c_void) -> *mut c_void;
    fn oracle_afr_release_frame(source: *mut c_void, frame: *mut c_void);
}

struct Source(*mut c_void);

impl Drop for Source {
    fn drop(&mut self) {
        // SAFETY: the source `new` made, with no frame held.
        unsafe {
            oracle_afr_free_async_cache(self.0);
            oracle_afr_source_free(self.0);
        }
    }
}

/// `count` frames through `source`; the sum of the timestamps that came out.
fn run(
    source: &Source,
    input: &mut obs_source_frame,
    count: u64,
    (cache, get, release): (Cache, Get, Release),
) -> u64 {
    let mut sum = 0_u64;
    for timestamp in 0..count {
        input.timestamp = timestamp;
        // SAFETY: the live source and a complete frame; the frame taken out
        // is given back once.
        unsafe {
            let made = cache(source.0, (&raw const *input).cast());
            oracle_afr_queue(source.0, made);
            oracle_afr_tick(source.0);
            let frame = get(source.0);
            sum = sum.wrapping_add((*frame.cast::<obs_source_frame>()).timestamp);
            release(source.0, frame);
        }
    }
    sum
}

fn unit(criterion: &mut Criterion, name: &str, width: u32, height: u32, count: u64) {
    let pixels = usize::try_from(width).unwrap_or(0) * usize::try_from(height).unwrap_or(0);
    let mut data = vec![0x40_u8; pixels * 2];
    // SAFETY: a plain C struct for which zero is a value.
    let mut input: obs_source_frame = unsafe { core::mem::zeroed() };
    input.data[0] = data.as_mut_ptr();
    input.data[1] = data.as_mut_ptr().wrapping_add(pixels);
    input.linesize[0] = width;
    input.linesize[1] = width;
    input.width = width;
    input.height = height;
    input.format = vf::NV12;
    input.full_range = true;
    input.trc = video_trc::SRGB;
    let mut other = input;
    // SAFETY: the oracle allocates a source.
    let sources = unsafe { [oracle_afr_source_new(), oracle_afr_source_new()] }.map(Source);
    pair(
        criterion,
        name,
        || {
            run(
                &sources[0],
                &mut input,
                count,
                (
                    cache::cache_video,
                    frames::obs_source_get_frame,
                    frames::obs_source_release_frame,
                ),
            )
        },
        || {
            run(
                &sources[1],
                &mut other,
                count,
                (
                    oracle_afr_cache_video,
                    oracle_afr_get_frame,
                    oracle_afr_release_frame,
                ),
            )
        },
    );
}

pub fn benchmarks(criterion: &mut Criterion) {
    unit(criterion, "source_async_frames/2x2", 2, 2, 256);
    unit(criterion, "source_async_frames/1080p", 1920, 1080, 4);
}
