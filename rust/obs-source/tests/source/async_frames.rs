//! Tier 1: `obs_source::ffi::async_frames`, the owner of a source's async
//! frames (#7690), over the real `struct obs_source` layout, real frames and
//! the source's own recursive `async_mutex`:
//!
//! - a caller holds a frame while the source changes size and format: the
//!   frame keeps its memory until the caller gives it back;
//! - a frame given back is the next one its cache entry hands out;
//! - several threads output, in changing sizes and formats, while another
//!   one ticks, takes, reads and gives back frames.
use core::ffi::{c_int, c_long, c_void};
use core::mem::{align_of, offset_of, size_of};
use obs_source::conversion_plan::{video_format as vf, video_trc};
use obs_source::ffi::async_frames::{
    AsyncFrames, CacheEntry, Fields, Frame, HeldFrame, Slot, Source,
};
use obs_source::ffi::source_async_cache::{cache_video, free_async_cache};
use obs_source::ffi::source_frame_copy_data::obs_source_frame;
use obs_source::ffi::source_get_release_frame::{obs_source_get_frame, obs_source_release_frame};
use std::sync::atomic::{AtomicUsize, Ordering};

unsafe extern "C" {
    fn oracle_afr_source_new() -> *mut c_void;
    fn oracle_afr_source_free(source: *mut c_void);
    fn oracle_afr_take_destroyed() -> usize;
    fn oracle_afr_layout(out: *mut usize, max: usize) -> usize;
}

/// A live source with nothing queued or cached. Dropping it frees the
/// cache first, so every test ends with a source that gave all back.
pub(crate) struct Live(Source);

// SAFETY: every access to the source's async frames is under its own
// `async_mutex`; the source outlives the threads (`thread::scope`).
unsafe impl Sync for Live {}

impl Live {
    fn new() -> Self {
        // SAFETY: the oracle allocates a source; it lives until `drop`.
        Self(unsafe { Source::new(oracle_afr_source_new()) }.unwrap())
    }
    fn frames(&self) -> AsyncFrames {
        AsyncFrames::lock(self.0)
    }
    /// What `obs_source_output_video_internal()` does with a frame: false
    /// if the queue was full.
    fn output(&self, input: &Input) -> bool {
        // SAFETY: the live source and a complete frame.
        let made = unsafe {
            Frame::new(cache_video(
                self.0.as_ptr(),
                (&raw const input.frame).cast(),
            ))
        };
        let Some(made) = made else {
            return false;
        };
        let frames = self.frames();
        // SAFETY: the reference `cache_video()` added for this caller.
        if !unsafe { made.release() } {
            frames.push(made);
        }
        true
    }
    /// What `async_tick()` does with the slots.
    fn tick(&self) {
        let frames = self.frames();
        if let Some(current) = frames.frame(Slot::Cur) {
            frames.recycle(current);
        }
        let next = frames.queued_frame(0);
        frames.erase_front();
        frames.set_frame(Slot::Cur, next);
    }
    fn take(&self) -> Option<HeldFrame> {
        HeldFrame::take(self.0)
    }
    /// Each cache entry's frame and `used`.
    fn cache(&self) -> Vec<(Frame, bool)> {
        let frames = self.frames();
        (0..frames.cached())
            .map(|i| (frames.entry_frame(i).unwrap(), frames.entry_used(i)))
            .collect()
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        // SAFETY: the live source, used by nothing else any more.
        unsafe {
            {
                let _locked = self.frames();
                free_async_cache(self.0.as_ptr());
            }
            oracle_afr_source_free(self.0.as_ptr());
        }
    }
}

/// A caller's frame, every byte of it `fill`.
struct Input {
    frame: obs_source_frame,
    _data: Vec<u8>,
}

/// The bytes of a frame of one of the formats used here.
fn frame_bytes(format: c_int, width: u32, height: u32) -> usize {
    let pixels = usize::try_from(width * height).unwrap();
    if format == vf::NV12 {
        pixels + pixels / 2
    } else {
        pixels * 4
    }
}

impl Input {
    fn new(format: c_int, width: u32, height: u32, fill: u8) -> Self {
        let mut data = vec![fill; frame_bytes(format, width, height)];
        // SAFETY: a plain C struct for which zero is a value.
        let mut frame: obs_source_frame = unsafe { core::mem::zeroed() };
        frame.data[0] = data.as_mut_ptr();
        frame.linesize[0] = if format == vf::NV12 { width } else { width * 4 };
        if format == vf::NV12 {
            let luma = usize::try_from(width * height).unwrap();
            frame.data[1] = data[luma..].as_mut_ptr();
            frame.linesize[1] = width;
        }
        frame.width = width;
        frame.height = height;
        frame.format = format;
        frame.full_range = true;
        frame.trc = video_trc::SRGB;
        frame.timestamp = u64::from(fill);
        Self { frame, _data: data }
    }
}

/// Reads all pixels of a frame the caller holds: the byte they all have.
fn read_fill(frame: Frame) -> u8 {
    // SAFETY: a live frame with a reference of its own.
    let raw = unsafe { &*frame.as_ptr().cast::<obs_source_frame>() };
    let mut fill = None;
    let mut plane = |data: *const u8, linesize: u32, bytes: u32, rows: u32| {
        for row in 0..rows {
            let start = usize::try_from(row * linesize).unwrap();
            // SAFETY: `rows` lines of `linesize` bytes in the frame's plane.
            let line = unsafe {
                core::slice::from_raw_parts(data.add(start), usize::try_from(bytes).unwrap())
            };
            for &byte in line {
                assert_eq!(*fill.get_or_insert(byte), byte, "a torn frame");
            }
        }
    };
    if raw.format == vf::NV12 {
        plane(raw.data[0], raw.linesize[0], raw.width, raw.height);
        plane(raw.data[1], raw.linesize[1], raw.width, raw.height / 2);
    } else {
        plane(raw.data[0], raw.linesize[0], raw.width * 4, raw.height);
    }
    fill.unwrap()
}

fn refs(frame: Frame) -> c_long {
    // SAFETY: a live frame that no other thread uses in these tests.
    unsafe { (*frame.as_ptr().cast::<obs_source_frame>()).refs }
}

fn destroyed() -> usize {
    // SAFETY: a counter of this thread.
    unsafe { oracle_afr_take_destroyed() }
}

#[test]
fn the_mirrored_structs_have_the_c_layout() {
    let mut c = [0_usize; 32];
    // SAFETY: the buffer holds the maximum passed.
    let count = unsafe { oracle_afr_layout(c.as_mut_ptr(), c.len()) };
    assert_eq!(
        c[..count],
        [
            size_of::<CacheEntry>(),
            align_of::<CacheEntry>(),
            offset_of!(CacheEntry, frame),
            offset_of!(CacheEntry, unused_count),
            offset_of!(CacheEntry, used),
            size_of::<Fields>(),
            align_of::<Fields>(),
            offset_of!(Fields, frames),
            offset_of!(Fields, cache),
            offset_of!(Fields, cur),
            offset_of!(Fields, prev),
            offset_of!(Fields, cache_format),
            offset_of!(Fields, cache_full_range),
            offset_of!(Fields, cache_trc),
            offset_of!(Fields, cache_width),
            offset_of!(Fields, cache_height),
        ]
    );
}

#[test]
fn a_held_frame_stays_valid_when_the_size_and_the_format_change() {
    let source = Live::new();
    assert!(source.output(&Input::new(vf::BGRA, 16, 8, 0x11)));
    source.tick();
    let held = source.take().expect("a current frame");
    assert_eq!(refs(held.frame()), 2);
    destroyed();

    // a new size, then a new format: each replaces the cache
    assert!(source.output(&Input::new(vf::BGRA, 64, 32, 0x22)));
    assert!(source.output(&Input::new(vf::NV12, 64, 32, 0x33)));

    assert_eq!(destroyed(), 1, "only the 64x32 BGRA frame");
    assert!(source.cache().iter().all(|&(f, _)| f != held.frame()));
    assert_eq!(refs(held.frame()), 1, "the holder's reference is the last");
    assert_eq!((held.frame().width(), held.frame().height()), (16, 8));
    assert_eq!(held.frame().format(), vf::BGRA);
    assert_eq!(read_fill(held.frame()), 0x11);

    drop(held);
    assert_eq!(
        destroyed(),
        1,
        "the cache let go of it: gone with its holder"
    );

    source.tick();
    let next = source.take().expect("the frame in the new format");
    assert_eq!(next.frame().format(), vf::NV12);
    assert_eq!(read_fill(next.frame()), 0x33);
}

#[test]
fn a_dropped_frame_goes_back_to_its_cache_entry() {
    let source = Live::new();
    assert!(source.output(&Input::new(vf::BGRA, 16, 8, 1)));
    source.tick();
    let held = source.take().unwrap();
    let frame = held.frame();
    assert_eq!(source.cache(), [(frame, true)]);
    assert!(source.take().is_none(), "the slot is empty after a get");
    destroyed();

    drop(held);

    assert_eq!(destroyed(), 0);
    assert_eq!(source.cache(), [(frame, false)]);
    assert_eq!(refs(frame), 1, "the cache's own reference");
    assert!(source.output(&Input::new(vf::BGRA, 16, 8, 2)));
    assert_eq!(source.cache(), [(frame, true)], "the same frame again");
}

#[test]
fn a_frame_crosses_the_c_api_with_its_reference() {
    let source = Live::new();
    assert!(source.output(&Input::new(vf::BGRA, 16, 8, 7)));
    source.tick();
    // SAFETY: the live source, and the frame it hands out, given back once.
    unsafe {
        let raw = obs_source_get_frame(source.0.as_ptr());
        let frame = Frame::new(raw).unwrap();
        assert_eq!(refs(frame), 2);
        let held = HeldFrame::from_raw(source.0, frame);
        assert_eq!(held.into_raw(), raw);
        assert_eq!(refs(frame), 2, "into_raw keeps the reference");
        obs_source_release_frame(source.0.as_ptr(), raw);
        assert_eq!(refs(frame), 1);
        assert_eq!(source.cache(), [(frame, false)]);
    }
}

/// `async_tick()` holds `async_mutex` while a filter runs, and the filter
/// can give a frame back on the same thread.
#[test]
fn a_frame_can_be_dropped_inside_the_mutex() {
    let source = Live::new();
    assert!(source.output(&Input::new(vf::BGRA, 16, 8, 7)));
    source.tick();
    let held = source.take().unwrap();
    let frame = held.frame();

    let locked = source.frames();
    assert!(locked.entry_used(0));
    drop(held);
    assert_eq!(locked.entry_frame(0), Some(frame));
    assert!(!locked.entry_used(0), "the outer guard sees the change");
    drop(locked);
}

/// Output against render, as in libobs: the output threads fill the cache
/// and the queue in changing sizes and formats, the render thread ticks and
/// takes frames, and holds two at a time over the changes.
#[test]
fn output_threads_change_the_format_while_the_render_thread_holds_frames() {
    const OUTPUTS: usize = 2;
    const FRAMES: usize = 400;
    let shapes = [
        (vf::BGRA, 16, 8),
        (vf::NV12, 16, 8),
        (vf::BGRA, 32, 16),
        (vf::BGRA, 16, 16),
    ];
    let source = Live::new();
    let running = AtomicUsize::new(OUTPUTS);
    let mut seen = 0_usize;
    std::thread::scope(|scope| {
        for output in 0..OUTPUTS {
            let (source, running) = (&source, &running);
            scope.spawn(move || {
                for i in 0..FRAMES {
                    // each shape for a few frames, the threads out of step
                    let (format, width, height) = shapes[(i / 5 + output) % shapes.len()];
                    let fill = u8::try_from(i % 251).unwrap();
                    source.output(&Input::new(format, width, height, fill));
                    if i % 8 == 0 {
                        std::thread::yield_now();
                    }
                }
                running.fetch_sub(1, Ordering::Release);
            });
        }
        let mut previous: Option<(HeldFrame, u8)> = None;
        loop {
            let done = running.load(Ordering::Acquire) == 0;
            source.tick();
            let Some(held) = source.take() else {
                if done {
                    break;
                }
                std::thread::yield_now();
                continue;
            };
            seen += 1;
            let fill = read_fill(held.frame());
            assert_eq!(held.frame().timestamp(), u64::from(fill));
            // the one from before is unchanged after all that happened
            if let Some((old, old_fill)) = previous.replace((held, fill)) {
                assert_eq!(read_fill(old.frame()), old_fill);
            }
        }
    });
    assert!(seen > 0);
    let frames = source.frames();
    assert_eq!(frames.queued(), 0);
    for i in 0..frames.cached() {
        assert_eq!(refs(frames.entry_frame(i).unwrap()), 1);
        assert!(!frames.entry_used(i), "every frame came back");
    }
}
