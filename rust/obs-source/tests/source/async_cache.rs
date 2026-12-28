//! Tier 1: `obs_source::async_cache` over a recording model of an async
//! source: `async_mutex`, the frame queue, the cache array and its entries,
//! the cache's key fields, the frames' fields and refs, and the frame calls
//! (`obs_source_frame_create()`, `obs_source_frame_destroy()`,
//! `obs_source_frame_copy()`), one access at a time, mirroring the
//! `test_source_async_cache` cases: the first frame, the first unused entry
//! taken while the others age, entries aged out and erased from the last,
//! used entries passed by, a new entry pushed after the ageing, a reset by
//! size or convert type (references dropped, frames destroyed at 0, the
//! slots cleared, the new size stored after the free), a format of the same
//! convert type keeping the cache, the overflow at `MAX_ASYNC_FRAMES` and
//! the count re-read by the loops. The model fails a test on any field,
//! entry or frame touched with `async_mutex` in the wrong state (the copy
//! only after the unlock, everything else under it).
use core::ffi::c_long;
use obs_source::async_cache::{Host, cache_video, clean_cache, free_async_cache};
use obs_source::conversion_plan::{video_format as vf, video_trc};
use obs_source::frame_copy::MAX_ASYNC_FRAMES;
use std::cell::RefCell;
use std::collections::BTreeMap;

/// The frame the source outputs (the copy's source).
const INPUT: u32 = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Lock,
    Unlock,
    Queued,
    CacheWidth,
    CacheHeight,
    CacheFormat,
    CacheFullRange,
    CacheTrc,
    SetCacheWidth(u32),
    SetCacheHeight(u32),
    SetCacheFormat(i32),
    SetCacheFullRange(bool),
    SetCacheTrc(u8),
    Width(u32),
    Height(u32),
    Format(u32),
    FullRange(u32),
    Trc(u32),
    SetFormat(u32, i32),
    ClearPrevFrame(u32),
    SetRefs(u32, c_long),
    AddRef(u32),
    DropRef(u32),
    CacheLen,
    EntryFrame(usize),
    EntryUsed(usize),
    SetEntryUsed(usize, bool),
    EntryCount(usize),
    SetEntryCount(usize, c_long),
    Erase(usize),
    Push(u32),
    ClearCache,
    ClearQueue,
    ClearCur,
    ClearPrev,
    Create(i32, u32, u32),
    Destroy(u32),
    Copy(u32, u32),
}
use Event::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Frame {
    width: u32,
    height: u32,
    format: i32,
    full_range: bool,
    trc: u8,
    prev_frame: bool,
    refs: c_long,
    destroyed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    frame: u32,
    used: bool,
    count: c_long,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct CacheKey {
    width: u32,
    height: u32,
    format: i32,
    full_range: bool,
    trc: u8,
}

#[derive(Default)]
struct State {
    locked: bool,
    queue: Vec<u32>,
    cache: Vec<Entry>,
    key: CacheKey,
    frames: BTreeMap<u32, Frame>,
    cur: Option<u32>,
    prev: Option<u32>,
    next_id: u32,
    events: Vec<Event>,
    /// The source profiler's counts (#5992): one per frame, refused or not.
    received: Vec<bool>,
}

struct Model {
    s: RefCell<State>,
}

fn frame(format: i32, width: u32, height: u32) -> Frame {
    Frame {
        width,
        height,
        format,
        full_range: true,
        trc: video_trc::SRGB,
        prev_frame: false,
        refs: 1,
        destroyed: false,
    }
}

/// The cache's key of 2x2 full range sRGB BGRA.
const BGRA_KEY: CacheKey = CacheKey {
    width: 2,
    height: 2,
    format: vf::BGRA,
    full_range: true,
    trc: video_trc::SRGB,
};

impl Model {
    /// A source whose cache's key is `key`, outputting `input`.
    fn new(key: CacheKey, input: Frame) -> Self {
        let mut s = State {
            key,
            next_id: 500,
            ..State::default()
        };
        s.frames.insert(INPUT, input);
        Model { s: RefCell::new(s) }
    }
    /// Entries of BGRA 2x2 frames `id`, with `used` and `count`; the used
    /// ones are queued in order.
    fn entries(self, entries: &[(u32, bool, c_long)]) -> Self {
        {
            let mut s = self.s.borrow_mut();
            for &(id, used, count) in entries {
                s.frames.insert(id, frame(vf::BGRA, 2, 2));
                s.cache.push(Entry {
                    frame: id,
                    used,
                    count,
                });
                if used {
                    s.queue.push(id);
                }
            }
        }
        self
    }
    fn with(self, f: impl FnOnce(&mut State)) -> Self {
        f(&mut self.s.borrow_mut());
        self
    }
    fn push(&self, event: Event) {
        self.s.borrow_mut().events.push(event);
    }
    fn events(&self) -> Vec<Event> {
        std::mem::take(&mut self.s.borrow_mut().events)
    }
    #[track_caller]
    fn in_mutex(&self, what: &str) {
        assert!(self.s.borrow().locked, "{what} without async_mutex");
    }
    #[track_caller]
    fn live(&self, id: u32) -> Frame {
        let f = self.s.borrow().frames[&id];
        assert!(!f.destroyed, "frame {id} used after its destroy");
        f
    }
    fn frame_mut(&self, id: u32, f: impl FnOnce(&mut Frame)) {
        let mut s = self.s.borrow_mut();
        let frame = s.frames.get_mut(&id).unwrap();
        assert!(!frame.destroyed, "frame {id} used after its destroy");
        f(frame);
    }
    fn refs(&self, id: u32) -> c_long {
        self.s.borrow().frames[&id].refs
    }
    fn destroyed(&self, id: u32) -> bool {
        self.s.borrow().frames[&id].destroyed
    }
    fn cache(&self) -> Vec<Entry> {
        self.s.borrow().cache.clone()
    }
    fn key(&self) -> CacheKey {
        self.s.borrow().key
    }
    #[track_caller]
    fn entry(&self, index: usize) -> Entry {
        let s = self.s.borrow();
        assert!(index < s.cache.len(), "entry {index} past the cache");
        s.cache[index]
    }
    fn entry_mut(&self, index: usize, f: impl FnOnce(&mut Entry)) {
        let mut s = self.s.borrow_mut();
        assert!(index < s.cache.len(), "entry {index} past the cache");
        f(&mut s.cache[index]);
    }
}

/// `async_mutex`, held. The guard of a lock unlocks it when it is dropped;
/// the one of a test that starts inside the mutex does not.
struct Locked<'a> {
    model: &'a Model,
    unlock: bool,
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        if self.unlock && !std::thread::panicking() {
            self.model.unlock();
        }
    }
}

impl Model {
    fn unlock(&self) {
        self.in_mutex("unlock");
        self.s.borrow_mut().locked = false;
        self.push(Unlock);
    }
    /// Inside the mutex, for a step that runs there.
    #[allow(dead_code, reason = "not every model starts inside the mutex")]
    fn held(&self) -> Locked<'_> {
        Locked {
            model: self,
            unlock: false,
        }
    }
}

impl Host for Model {
    type Source = ();
    type Frame = u32;
    type Guard<'a> = Locked<'a>;
    fn lock(&self, (): ()) -> Locked<'_> {
        assert!(!self.s.borrow().locked, "locked twice");
        self.s.borrow_mut().locked = true;
        self.push(Lock);
        Locked {
            model: self,
            unlock: true,
        }
    }
    fn queued(&self, _: &Locked<'_>) -> usize {
        self.in_mutex("async_frames.num");
        self.push(Queued);
        self.s.borrow().queue.len()
    }
    fn count_received(&self, (): (), refused: bool) {
        self.in_mutex("the queue counters");
        self.s.borrow_mut().received.push(refused);
    }
    fn cache_width(&self, _: &Locked<'_>) -> u32 {
        self.in_mutex("async_cache_width");
        self.push(CacheWidth);
        self.key().width
    }
    fn cache_height(&self, _: &Locked<'_>) -> u32 {
        self.in_mutex("async_cache_height");
        self.push(CacheHeight);
        self.key().height
    }
    fn cache_format(&self, _: &Locked<'_>) -> i32 {
        self.in_mutex("async_cache_format");
        self.push(CacheFormat);
        self.key().format
    }
    fn cache_full_range(&self, _: &Locked<'_>) -> bool {
        self.in_mutex("async_cache_full_range");
        self.push(CacheFullRange);
        self.key().full_range
    }
    fn cache_trc(&self, _: &Locked<'_>) -> u8 {
        self.in_mutex("async_cache_trc");
        self.push(CacheTrc);
        self.key().trc
    }
    fn set_cache_width(&self, _: &Locked<'_>, width: u32) {
        self.in_mutex("async_cache_width");
        self.push(SetCacheWidth(width));
        self.s.borrow_mut().key.width = width;
    }
    fn set_cache_height(&self, _: &Locked<'_>, height: u32) {
        self.in_mutex("async_cache_height");
        self.push(SetCacheHeight(height));
        self.s.borrow_mut().key.height = height;
    }
    fn set_cache_format(&self, _: &Locked<'_>, format: i32) {
        self.in_mutex("async_cache_format");
        self.push(SetCacheFormat(format));
        self.s.borrow_mut().key.format = format;
    }
    fn set_cache_full_range(&self, _: &Locked<'_>, full_range: bool) {
        self.in_mutex("async_cache_full_range");
        self.push(SetCacheFullRange(full_range));
        self.s.borrow_mut().key.full_range = full_range;
    }
    fn set_cache_trc(&self, _: &Locked<'_>, trc: u8) {
        self.in_mutex("async_cache_trc");
        self.push(SetCacheTrc(trc));
        self.s.borrow_mut().key.trc = trc;
    }
    fn width(&self, frame: u32) -> u32 {
        self.in_mutex("a frame's width");
        self.push(Width(frame));
        self.live(frame).width
    }
    fn height(&self, frame: u32) -> u32 {
        self.in_mutex("a frame's height");
        self.push(Height(frame));
        self.live(frame).height
    }
    fn format(&self, frame: u32) -> i32 {
        self.in_mutex("a frame's format");
        self.push(Format(frame));
        self.live(frame).format
    }
    fn full_range(&self, frame: u32) -> bool {
        self.in_mutex("a frame's full_range");
        self.push(FullRange(frame));
        self.live(frame).full_range
    }
    fn trc(&self, frame: u32) -> u8 {
        self.in_mutex("a frame's trc");
        self.push(Trc(frame));
        self.live(frame).trc
    }
    fn set_format(&self, frame: u32, format: i32) {
        self.in_mutex("a frame's format");
        self.push(SetFormat(frame, format));
        self.frame_mut(frame, |f| f.format = format);
    }
    fn clear_prev_frame(&self, frame: u32) {
        self.in_mutex("a frame's prev_frame");
        self.push(ClearPrevFrame(frame));
        self.frame_mut(frame, |f| f.prev_frame = false);
    }
    fn set_refs(&self, frame: u32, refs: c_long) {
        self.in_mutex("a frame's refs");
        self.push(SetRefs(frame, refs));
        self.frame_mut(frame, |f| f.refs = refs);
    }
    fn add_ref(&self, frame: u32) {
        self.in_mutex("a frame's refs");
        self.push(AddRef(frame));
        self.frame_mut(frame, |f| f.refs += 1);
    }
    fn drop_ref(&self, frame: u32) -> c_long {
        self.in_mutex("a frame's refs");
        self.push(DropRef(frame));
        let mut left = 0;
        self.frame_mut(frame, |f| {
            f.refs -= 1;
            left = f.refs;
        });
        left
    }
    fn cache_len(&self, _: &Locked<'_>) -> usize {
        self.in_mutex("async_cache.num");
        self.push(CacheLen);
        self.s.borrow().cache.len()
    }
    fn entry_frame(&self, _: &Locked<'_>, index: usize) -> Option<u32> {
        self.in_mutex("an entry's frame");
        self.push(EntryFrame(index));
        Some(self.entry(index).frame)
    }
    fn entry_used(&self, _: &Locked<'_>, index: usize) -> bool {
        self.in_mutex("an entry's used");
        self.push(EntryUsed(index));
        self.entry(index).used
    }
    fn set_entry_used(&self, _: &Locked<'_>, index: usize, used: bool) {
        self.in_mutex("an entry's used");
        self.push(SetEntryUsed(index, used));
        self.entry_mut(index, |e| e.used = used);
    }
    fn entry_unused_count(&self, _: &Locked<'_>, index: usize) -> c_long {
        self.in_mutex("an entry's unused_count");
        self.push(EntryCount(index));
        self.entry(index).count
    }
    fn set_entry_unused_count(&self, _: &Locked<'_>, index: usize, count: c_long) {
        self.in_mutex("an entry's unused_count");
        self.push(SetEntryCount(index, count));
        self.entry_mut(index, |e| e.count = count);
    }
    fn erase_entry(&self, _: &Locked<'_>, index: usize) {
        self.in_mutex("da_erase(async_cache)");
        self.push(Erase(index));
        let _ = self.entry(index);
        self.s.borrow_mut().cache.remove(index);
    }
    fn push_entry(&self, _: &Locked<'_>, frame: u32) {
        self.in_mutex("da_push_back(async_cache)");
        self.push(Push(frame));
        self.s.borrow_mut().cache.push(Entry {
            frame,
            used: true,
            count: 0,
        });
    }
    fn clear_cache(&self, _: &Locked<'_>) {
        self.in_mutex("da_resize(async_cache)");
        self.push(ClearCache);
        self.s.borrow_mut().cache.clear();
    }
    fn clear_queue(&self, _: &Locked<'_>) {
        self.in_mutex("da_resize(async_frames)");
        self.push(ClearQueue);
        self.s.borrow_mut().queue.clear();
    }
    fn clear_cur_async_frame(&self, _: &Locked<'_>) {
        self.in_mutex("cur_async_frame");
        self.push(ClearCur);
        self.s.borrow_mut().cur = None;
    }
    fn clear_prev_async_frame(&self, _: &Locked<'_>) {
        self.in_mutex("prev_async_frame");
        self.push(ClearPrev);
        self.s.borrow_mut().prev = None;
    }
    fn create(&self, format: i32, width: u32, height: u32) -> Option<u32> {
        self.in_mutex("obs_source_frame_create()");
        self.push(Create(format, width, height));
        let mut s = self.s.borrow_mut();
        let id = s.next_id;
        s.next_id += 1;
        // bzalloc'd: refs 0 until the cache sets them
        let mut made = frame(format, width, height);
        made.refs = 0;
        s.frames.insert(id, made);
        Some(id)
    }
    fn destroy(&self, frame: u32) {
        self.in_mutex("obs_source_frame_destroy()");
        self.push(Destroy(frame));
        self.frame_mut(frame, |f| f.destroyed = true);
    }
    fn copy(&self, dst: u32, src: u32) {
        assert!(
            !self.s.borrow().locked,
            "obs_source_frame_copy() under async_mutex"
        );
        self.push(Copy(dst, src));
        let from = self.live(src);
        // the metadata obs_source_frame_copy() copies; the format and the
        // size stay the cache's
        self.frame_mut(dst, |f| {
            f.full_range = from.full_range;
            f.trc = from.trc;
        });
    }
}

/// The reads of the two keys, in source order.
fn key_reads() -> Vec<Event> {
    vec![
        Queued,
        CacheWidth,
        CacheHeight,
        CacheFormat,
        CacheFullRange,
        CacheTrc,
        Width(INPUT),
        Height(INPUT),
        Format(INPUT),
        FullRange(INPUT),
        Trc(INPUT),
    ]
}

/// The stores of the input's format, range and trc.
fn key_stores(format: i32, full_range: bool, trc: u8) -> Vec<Event> {
    vec![
        Format(INPUT),
        SetCacheFormat(format),
        FullRange(INPUT),
        SetCacheFullRange(full_range),
        Trc(INPUT),
        SetCacheTrc(trc),
    ]
}

fn cat(parts: &[&[Event]]) -> Vec<Event> {
    parts.concat()
}

#[test]
fn first_frame_makes_an_entry() {
    let mut input = frame(vf::BGRA, 2, 2);
    input.trc = video_trc::PQ;
    let m = Model::new(CacheKey::default(), input);

    assert_eq!(cache_video(&m, (), INPUT), Some(500));

    // A zero key: the size differs, so the empty cache is reset.
    let expected = cat(&[
        &[Lock],
        &key_reads(),
        &[CacheLen, ClearCache, ClearQueue, ClearCur, ClearPrev],
        &[
            Width(INPUT),
            SetCacheWidth(2),
            Height(INPUT),
            SetCacheHeight(2),
        ],
        &key_stores(vf::BGRA, true, video_trc::PQ),
        &[CacheLen, CacheLen],
        &[Width(INPUT), Height(INPUT), Create(vf::BGRA, 2, 2)],
        &[
            SetRefs(500, 1),
            Push(500),
            AddRef(500),
            Unlock,
            Copy(500, INPUT),
        ],
    ]);
    assert_eq!(m.events(), expected);
    assert_eq!(
        m.cache(),
        [Entry {
            frame: 500,
            used: true,
            count: 0
        }]
    );
    assert_eq!(m.refs(500), 2);
    assert_eq!(
        m.key(),
        CacheKey {
            trc: video_trc::PQ,
            ..BGRA_KEY
        }
    );
}

#[test]
fn first_unused_entry_is_taken_and_the_rest_age() {
    // BGRX is BGRA's convert type: the cache is kept.
    let m = Model::new(BGRA_KEY, frame(vf::BGRX, 2, 2))
        .entries(&[(1, true, 0), (2, false, 0), (3, false, 2)])
        .with(|s| {
            s.frames.get_mut(&2).unwrap().prev_frame = true;
            s.frames.get_mut(&3).unwrap().prev_frame = true;
        });

    assert_eq!(cache_video(&m, (), INPUT), Some(2));

    let expected = cat(&[
        &[Lock],
        &key_reads(),
        &key_stores(vf::BGRX, true, video_trc::SRGB),
        &[
            CacheLen,
            EntryUsed(0),
            CacheLen,
            EntryUsed(1),
            EntryFrame(1),
        ],
        &[SetFormat(2, vf::BGRX), ClearPrevFrame(2)],
        &[SetEntryUsed(1, true), SetEntryCount(1, 0)],
        // clean_cache(): the count once, then the last entry first
        &[CacheLen, EntryUsed(2), EntryCount(2), SetEntryCount(2, 3)],
        &[EntryUsed(1), EntryCount(1), EntryUsed(0), EntryCount(0)],
        &[AddRef(2), Unlock, Copy(2, INPUT)],
    ]);
    assert_eq!(m.events(), expected);
    assert_eq!(
        m.cache(),
        [
            Entry {
                frame: 1,
                used: true,
                count: 0
            },
            Entry {
                frame: 2,
                used: true,
                count: 0
            },
            Entry {
                frame: 3,
                used: false,
                count: 3
            },
        ]
    );
    assert_eq!(m.refs(2), 2);
    assert!(!m.live(2).prev_frame);
    assert!(m.live(3).prev_frame);
    assert_eq!(m.live(3).format, vf::BGRA);
    assert_eq!(m.key().format, vf::BGRX);
}

#[test]
fn entries_at_the_limit_are_destroyed_from_the_last() {
    let m = Model::new(BGRA_KEY, frame(vf::BGRA, 2, 2)).entries(&[
        (1, true, 0),
        (2, false, 0),
        (3, false, 4),
        (4, false, 2),
        (5, false, 4),
    ]);

    assert_eq!(cache_video(&m, (), INPUT), Some(2));

    let events = m.events();
    let clean = events
        .iter()
        .rposition(|e| *e == SetEntryCount(1, 0))
        .unwrap();
    assert_eq!(
        events[clean + 1..],
        [
            CacheLen,
            EntryUsed(4),
            EntryCount(4),
            SetEntryCount(4, 5),
            EntryFrame(4),
            Destroy(5),
            Erase(4),
            EntryUsed(3),
            EntryCount(3),
            SetEntryCount(3, 3),
            EntryUsed(2),
            EntryCount(2),
            SetEntryCount(2, 5),
            EntryFrame(2),
            Destroy(3),
            Erase(2),
            EntryUsed(1),
            EntryCount(1),
            EntryUsed(0),
            EntryCount(0),
            AddRef(2),
            Unlock,
            Copy(2, INPUT),
        ]
    );
    assert_eq!(
        m.cache(),
        [
            Entry {
                frame: 1,
                used: true,
                count: 0
            },
            Entry {
                frame: 2,
                used: true,
                count: 0
            },
            Entry {
                frame: 4,
                used: false,
                count: 3
            },
        ]
    );
    assert!(m.destroyed(3));
    assert!(m.destroyed(5));
}

#[test]
fn used_entries_are_passed_by_and_a_new_one_pushed_after_the_ageing() {
    let m = Model::new(BGRA_KEY, frame(vf::BGRA, 2, 2))
        .entries(&[(1, true, 4), (2, true, 0)])
        .with(|s| s.queue.clear());

    assert_eq!(cache_video(&m, (), INPUT), Some(500));

    let expected = cat(&[
        &[Lock],
        &key_reads(),
        &key_stores(vf::BGRA, true, video_trc::SRGB),
        &[CacheLen, EntryUsed(0), CacheLen, EntryUsed(1), CacheLen],
        &[
            CacheLen,
            EntryUsed(1),
            EntryCount(1),
            EntryUsed(0),
            EntryCount(0),
        ],
        &[Width(INPUT), Height(INPUT), Create(vf::BGRA, 2, 2)],
        &[
            SetRefs(500, 1),
            Push(500),
            AddRef(500),
            Unlock,
            Copy(500, INPUT),
        ],
    ]);
    assert_eq!(m.events(), expected);
    assert_eq!(m.cache().len(), 3);
    // a used entry keeps its count
    assert_eq!(m.entry(0).count, 4);
}

#[test]
fn a_new_size_resets_the_cache() {
    let m = Model::new(BGRA_KEY, frame(vf::BGRA, 4, 2))
        .entries(&[(1, true, 0), (2, true, 0), (3, false, 1)])
        .with(|s| {
            // the render holds frame 1 with a reference of its own
            s.frames.get_mut(&1).unwrap().refs = 2;
            s.cur = Some(1);
            s.prev = Some(2);
        });

    assert_eq!(cache_video(&m, (), INPUT), Some(500));

    let expected = cat(&[
        &[Lock],
        &key_reads(),
        &[CacheLen, EntryFrame(0), DropRef(1)],
        &[CacheLen, EntryFrame(1), DropRef(2), Destroy(2)],
        &[CacheLen, EntryFrame(2), DropRef(3), Destroy(3)],
        &[CacheLen, ClearCache, ClearQueue, ClearCur, ClearPrev],
        &[
            Width(INPUT),
            SetCacheWidth(4),
            Height(INPUT),
            SetCacheHeight(2),
        ],
        &key_stores(vf::BGRA, true, video_trc::SRGB),
        &[CacheLen, CacheLen],
        &[Width(INPUT), Height(INPUT), Create(vf::BGRA, 4, 2)],
        &[
            SetRefs(500, 1),
            Push(500),
            AddRef(500),
            Unlock,
            Copy(500, INPUT),
        ],
    ]);
    assert_eq!(m.events(), expected);
    assert_eq!(m.refs(1), 1);
    assert!(!m.destroyed(1));
    assert!(m.destroyed(2));
    assert!(m.destroyed(3));
    assert_eq!(m.s.borrow().cur, None);
    assert_eq!(m.s.borrow().prev, None);
    assert!(m.s.borrow().queue.is_empty());
    assert_eq!(m.cache().len(), 1);
    assert_eq!(m.key().width, 4);
}

#[test]
fn a_new_height_resets_the_cache() {
    let m = Model::new(BGRA_KEY, frame(vf::BGRA, 2, 1)).entries(&[(1, false, 0)]);
    assert_eq!(cache_video(&m, (), INPUT), Some(500));
    assert!(m.destroyed(1));
    assert_eq!(
        m.key(),
        CacheKey {
            height: 1,
            ..BGRA_KEY
        }
    );
}

#[test]
fn convert_type_decides_the_reset() {
    let i420 = CacheKey {
        format: vf::I420,
        ..BGRA_KEY
    };
    // A YUV frame's range is not its convert type: kept, entry 1 reused.
    let mut limited = frame(vf::I420, 2, 2);
    limited.full_range = false;
    let m = Model::new(i420, limited).entries(&[(1, false, 0)]);
    assert_eq!(cache_video(&m, (), INPUT), Some(1));
    assert!(!m.destroyed(1));
    assert_eq!(m.live(1).format, vf::I420);
    assert!(!m.key().full_range);

    // PQ I420 is another convert type.
    let mut pq = frame(vf::I420, 2, 2);
    pq.trc = video_trc::PQ;
    let m = Model::new(i420, pq).entries(&[(1, false, 0)]);
    assert_eq!(cache_video(&m, (), INPUT), Some(500));
    assert!(m.destroyed(1));

    // So is a limited range RGB key.
    let m = Model::new(
        CacheKey {
            full_range: false,
            ..BGRA_KEY
        },
        frame(vf::BGRA, 2, 2),
    )
    .entries(&[(1, false, 0)]);
    assert_eq!(cache_video(&m, (), INPUT), Some(500));
    assert!(m.destroyed(1));

    // NV12 against I420.
    let m = Model::new(i420, frame(vf::NV12, 2, 2)).entries(&[(1, false, 0)]);
    assert_eq!(cache_video(&m, (), INPUT), Some(500));
    assert!(m.destroyed(1));
}

#[test]
fn a_full_queue_frees_the_cache_and_refuses_the_frame() {
    for queued in [MAX_ASYNC_FRAMES, MAX_ASYNC_FRAMES + 3] {
        let m = Model::new(BGRA_KEY, frame(vf::I420, 4, 2))
            .entries(&[(1, true, 0), (2, false, 3)])
            .with(|s| {
                s.frames.get_mut(&1).unwrap().refs = 2;
                s.queue = vec![1; queued];
                s.cur = Some(1);
                s.prev = Some(2);
            });

        assert_eq!(cache_video(&m, (), INPUT), None);

        let expected = cat(&[
            &[Lock],
            &key_reads(),
            &[CacheLen, EntryFrame(0), DropRef(1)],
            &[CacheLen, EntryFrame(1), DropRef(2), Destroy(2)],
            &[
                CacheLen, ClearCache, ClearQueue, ClearCur, ClearPrev, Unlock,
            ],
        ]);
        assert_eq!(m.events(), expected, "{queued}");
        // the key stays, nothing is copied
        assert_eq!(m.key(), BGRA_KEY);
        assert_eq!(m.refs(1), 1);
        assert!(m.cache().is_empty());
        assert!(m.s.borrow().queue.is_empty());
    }
}

#[test]
fn one_below_the_limit_is_cached() {
    let m = Model::new(BGRA_KEY, frame(vf::BGRA, 2, 2))
        .entries(&[(1, false, 0)])
        .with(|s| s.queue = vec![1; MAX_ASYNC_FRAMES - 1]);
    assert_eq!(cache_video(&m, (), INPUT), Some(1));
}

#[test]
fn free_async_cache_reads_the_count_before_each_entry() {
    let m = Model::new(BGRA_KEY, frame(vf::BGRA, 2, 2))
        .entries(&[(1, true, 0), (2, false, 1)])
        .with(|s| {
            s.frames.get_mut(&2).unwrap().refs = 3;
            s.cur = Some(1);
            s.locked = true;
        });

    free_async_cache(&m, &m.held());

    assert_eq!(
        m.events(),
        [
            CacheLen,
            EntryFrame(0),
            DropRef(1),
            Destroy(1),
            CacheLen,
            EntryFrame(1),
            DropRef(2),
            CacheLen,
            ClearCache,
            ClearQueue,
            ClearCur,
            ClearPrev,
        ]
    );
    assert_eq!(m.refs(2), 2);
    assert!(m.destroyed(1));
    assert!(m.cache().is_empty());
}

#[test]
fn free_async_cache_on_an_empty_cache() {
    let m = Model::new(BGRA_KEY, frame(vf::BGRA, 2, 2)).with(|s| {
        s.queue = vec![INPUT];
        s.prev = Some(INPUT);
        s.locked = true;
    });
    free_async_cache(&m, &m.held());
    assert_eq!(
        m.events(),
        [CacheLen, ClearCache, ClearQueue, ClearCur, ClearPrev]
    );
    assert!(m.s.borrow().queue.is_empty());
    assert_eq!(m.s.borrow().prev, None);
    assert_eq!(m.refs(INPUT), 1);
}

#[test]
fn clean_cache_reads_the_count_once() {
    let m = Model::new(BGRA_KEY, frame(vf::BGRA, 2, 2))
        .entries(&[(1, false, 4), (2, false, 4)])
        .with(|s| s.locked = true);

    clean_cache(&m, &m.held());

    assert_eq!(
        m.events(),
        [
            CacheLen,
            EntryUsed(1),
            EntryCount(1),
            SetEntryCount(1, 5),
            EntryFrame(1),
            Destroy(2),
            Erase(1),
            EntryUsed(0),
            EntryCount(0),
            SetEntryCount(0, 5),
            EntryFrame(0),
            Destroy(1),
            Erase(0),
        ]
    );
    assert!(m.cache().is_empty());
}

#[test]
fn clean_cache_on_an_empty_cache() {
    let m = Model::new(BGRA_KEY, frame(vf::BGRA, 2, 2)).with(|s| s.locked = true);
    clean_cache(&m, &m.held());
    assert_eq!(m.events(), [CacheLen]);
}

/// The source profiler's counters (#5992): every frame counts as output,
/// and one that a full queue refuses also as refused.
#[test]
fn each_frame_is_counted_and_a_refused_one_as_refused() {
    let m = Model::new(BGRA_KEY, frame(vf::BGRA, 2, 2))
        .entries(&[(1, false, 0)])
        .with(|s| s.queue = vec![1; MAX_ASYNC_FRAMES - 1]);
    assert_eq!(cache_video(&m, (), INPUT), Some(1));
    assert_eq!(m.s.borrow().received, [false]);

    let m = Model::new(BGRA_KEY, frame(vf::BGRA, 2, 2))
        .entries(&[(1, false, 0)])
        .with(|s| s.queue = vec![1; MAX_ASYNC_FRAMES]);
    assert_eq!(cache_video(&m, (), INPUT), None);
    assert_eq!(m.s.borrow().received, [true]);
}
