//! Tier 1: `obs_source::async_tick` over a recording model of an async
//! source: `async_mutex`, the deinterlace mode, the two frame slots, the
//! queue with its frames' timestamps and refs, `last_sys_timestamp`,
//! `last_frame_ts`, `async_unbuffered`, `async_update_texture`, the canvas
//! frame time and the calls (`remove_async_frame()`,
//! `deinterlace_process_last_frame()`, `filter_async_video()`,
//! `set_async_texture_size()`), one access at a time, mirroring the
//! `test_source_async_tick_entry` cases: the empty queue, the frames the
//! pacing drops and takes, the held frame released first, a filter that
//! keeps, replaces or drops the frame and the references around it, the
//! deinterlace route with the previous frame filtered first, the mode read
//! twice, the texture size only with a frame left, and the heap copy of
//! the timestamps past `MAX_ASYNC_FRAMES`. The textures are remade inside
//! the graphics context, entered only after the unlock (#7690), and not at
//! all when they fit or when a draw took the frame meanwhile. The model
//! fails a test on any field, frame or call touched with `async_mutex` in
//! the wrong state (the frame time only before the lock, graphics and the
//! texture size only without it, everything else under it).
use obs_source::async_tick::{
    Host, MAX_ASYNC_FRAMES, Released, Slot, async_tick, filter_frame, get_closest_frame,
};
use obs_source::async_upload::Format;
use std::cell::RefCell;
use std::collections::BTreeMap;

const MS: u64 = 1_000_000;
const SEC: u64 = 1_000_000_000;
const T: u64 = 1000 * SEC;
/// The canvas time of the tick, and of the one before.
const NOW: u64 = 7000 * SEC;
const BEFORE: u64 = NOW - 33 * MS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    FrameTime,
    Lock,
    Unlock,
    Deinterlacing,
    ProcessLast(u64),
    Frame(Slot),
    SetFrame(Slot, Option<u32>),
    Remove(u32),
    LastSys,
    SetLastSys(u64),
    LastFrameTs,
    SetLastFrameTs(u64),
    Unbuffered,
    Queued,
    QueuedFrame(usize),
    EraseFront,
    Timestamp(u32),
    AddRef(u32),
    DropRef(u32),
    Filter(u32),
    FrameFormat(u32),
    TextureFormat,
    EnterContext,
    LeaveContext,
    TextureSize(u32),
    SetUpdate(bool),
}

/// What the filter chain returns for a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Chain {
    Keep,
    Null,
    Other(u32),
}

/// What `deinterlace_process_last_frame()` leaves.
#[derive(Debug, Clone, Copy, Default)]
struct Deinterlace {
    prev: Option<u32>,
    cur: Option<u32>,
    /// The mode it leaves: a switch on another thread, which can come at
    /// any time, as `async_mutex` does not guard the mode (#7385).
    mode_after: Option<bool>,
}

#[derive(Default)]
struct State {
    deinterlacing: bool,
    cur: Option<u32>,
    prev: Option<u32>,
    queue: Vec<u32>,
    /// frame id -> (timestamp, refs)
    frames: BTreeMap<u32, (u64, i64)>,
    last_sys_timestamp: u64,
    last_frame_ts: u64,
    unbuffered: bool,
    update_texture: Option<bool>,
    locked: bool,
    events: Vec<Event>,
    chain: BTreeMap<u32, Chain>,
    texture_size: bool,
    /// The frame whose format the textures have.
    textures_fit: Option<u32>,
    in_graphics: bool,
    /// A draw on another thread takes the current frame just before the tick
    /// gets the graphics context.
    draw_first: bool,
    deinterlace: Deinterlace,
    /// remove_async_frame() switches the mode to this.
    remove_sets_mode: Option<bool>,
    /// The source profiler's queue counts (#5992): queued, dropped.
    counted: Vec<(usize, usize)>,
}

struct Model {
    s: RefCell<State>,
    now: u64,
}

impl Model {
    fn new() -> Self {
        let model = Model {
            s: RefCell::new(State::default()),
            now: NOW,
        };
        model.s.borrow_mut().last_sys_timestamp = BEFORE;
        model.s.borrow_mut().texture_size = true;
        model
    }
    /// Frames `id` at `ts`, queued in this order, each with one reference.
    fn queue(self, frames: &[(u32, u64)]) -> Self {
        {
            let mut s = self.s.borrow_mut();
            for &(id, ts) in frames {
                s.frames.insert(id, (ts, 1));
                s.queue.push(id);
            }
        }
        self
    }
    /// A frame that is not queued, with one reference.
    fn frame(self, id: u32, ts: u64) -> Self {
        self.s.borrow_mut().frames.insert(id, (ts, 1));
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
    fn refs(&self, id: u32) -> i64 {
        self.s.borrow().frames[&id].1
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
        self.push(Event::Unlock);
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
    fn frame_time(&self) -> u64 {
        assert!(!self.s.borrow().locked, "the frame time under async_mutex");
        self.push(Event::FrameTime);
        self.now
    }
    fn lock(&self, (): ()) -> Locked<'_> {
        assert!(!self.s.borrow().locked, "locked twice");
        self.s.borrow_mut().locked = true;
        self.push(Event::Lock);
        Locked {
            model: self,
            unlock: true,
        }
    }
    fn deinterlacing_enabled(&self, (): ()) -> bool {
        self.in_mutex("deinterlace_mode");
        self.push(Event::Deinterlacing);
        self.s.borrow().deinterlacing
    }
    fn deinterlace_process_last_frame(&self, (): (), sys_time: u64) {
        self.in_mutex("deinterlace_process_last_frame()");
        self.push(Event::ProcessLast(sys_time));
        let mut s = self.s.borrow_mut();
        let d = s.deinterlace;
        s.prev = d.prev;
        s.cur = d.cur;
        if let Some(mode) = d.mode_after {
            s.deinterlacing = mode;
        }
    }
    fn frame(&self, _: &Locked<'_>, slot: Slot) -> Option<u32> {
        self.in_mutex("a frame slot");
        self.push(Event::Frame(slot));
        let s = self.s.borrow();
        match slot {
            Slot::Cur => s.cur,
            Slot::Prev => s.prev,
        }
    }
    fn set_frame(&self, _: &Locked<'_>, slot: Slot, frame: Option<u32>) {
        self.in_mutex("a frame slot");
        self.push(Event::SetFrame(slot, frame));
        let mut s = self.s.borrow_mut();
        match slot {
            Slot::Cur => s.cur = frame,
            Slot::Prev => s.prev = frame,
        }
    }
    fn remove_async_frame(&self, (): (), frame: u32) {
        self.in_mutex("remove_async_frame()");
        self.push(Event::Remove(frame));
        let mut s = self.s.borrow_mut();
        if let Some(mode) = s.remove_sets_mode {
            s.deinterlacing = mode;
        }
    }
    fn last_sys_timestamp(&self, (): ()) -> u64 {
        self.in_mutex("last_sys_timestamp");
        self.push(Event::LastSys);
        self.s.borrow().last_sys_timestamp
    }
    fn set_last_sys_timestamp(&self, (): (), ts: u64) {
        self.in_mutex("last_sys_timestamp");
        self.push(Event::SetLastSys(ts));
        self.s.borrow_mut().last_sys_timestamp = ts;
    }
    fn last_frame_ts(&self, (): ()) -> u64 {
        self.in_mutex("last_frame_ts");
        self.push(Event::LastFrameTs);
        self.s.borrow().last_frame_ts
    }
    fn set_last_frame_ts(&self, (): (), ts: u64) {
        self.in_mutex("last_frame_ts");
        self.push(Event::SetLastFrameTs(ts));
        self.s.borrow_mut().last_frame_ts = ts;
    }
    fn async_unbuffered(&self, (): ()) -> bool {
        self.in_mutex("async_unbuffered");
        self.push(Event::Unbuffered);
        self.s.borrow().unbuffered
    }
    fn queued(&self, _: &Locked<'_>) -> usize {
        self.in_mutex("async_frames");
        self.push(Event::Queued);
        self.s.borrow().queue.len()
    }
    fn queued_frame(&self, _: &Locked<'_>, index: usize) -> Option<u32> {
        self.in_mutex("async_frames");
        self.push(Event::QueuedFrame(index));
        self.s.borrow().queue.get(index).copied()
    }
    fn erase_front(&self, _: &Locked<'_>) {
        self.in_mutex("async_frames");
        self.push(Event::EraseFront);
        self.s.borrow_mut().queue.remove(0);
    }
    fn count_queue(&self, (): (), queued: usize, dropped: usize) {
        self.in_mutex("the queue counters");
        self.s.borrow_mut().counted.push((queued, dropped));
    }
    fn timestamp(&self, frame: u32) -> u64 {
        self.in_mutex("a frame's timestamp");
        self.push(Event::Timestamp(frame));
        self.s.borrow().frames[&frame].0
    }
    fn add_ref(&self, frame: u32) {
        self.in_mutex("a frame's refs");
        self.push(Event::AddRef(frame));
        self.s.borrow_mut().frames.get_mut(&frame).unwrap().1 += 1;
    }
    fn drop_ref(&self, frame: u32) {
        self.in_mutex("a frame's refs");
        self.push(Event::DropRef(frame));
        self.s.borrow_mut().frames.get_mut(&frame).unwrap().1 -= 1;
    }
    fn filter_async_video(&self, (): (), frame: u32) -> Option<u32> {
        self.in_mutex("filter_async_video()");
        self.push(Event::Filter(frame));
        match self
            .s
            .borrow()
            .chain
            .get(&frame)
            .copied()
            .unwrap_or(Chain::Keep)
        {
            Chain::Keep => Some(frame),
            Chain::Null => None,
            Chain::Other(other) => Some(other),
        }
    }
    fn frame_format(&self, frame: u32) -> Format {
        self.in_mutex("a frame's format");
        self.push(Event::FrameFormat(frame));
        format_of(frame)
    }
    fn texture_format(&self, (): ()) -> Format {
        self.in_mutex("the textures' format");
        self.push(Event::TextureFormat);
        self.s
            .borrow()
            .textures_fit
            .map(format_of)
            .unwrap_or_default()
    }
    fn enter_context(&self, _: &Released) {
        assert!(!self.s.borrow().locked, "graphics under async_mutex");
        self.push(Event::EnterContext);
        let mut s = self.s.borrow_mut();
        s.in_graphics = true;
        if s.draw_first {
            s.cur = None;
            s.update_texture = Some(false);
        }
    }
    fn leave_context(&self) {
        assert!(!self.s.borrow().locked, "graphics left under async_mutex");
        self.push(Event::LeaveContext);
        assert!(std::mem::take(&mut self.s.borrow_mut().in_graphics));
    }
    fn set_async_texture_size(&self, (): (), frame: Format) -> bool {
        assert!(!self.s.borrow().locked, "the textures under async_mutex");
        assert!(self.s.borrow().in_graphics, "the textures out of graphics");
        assert_eq!(frame, format_of(frame.width));
        self.push(Event::TextureSize(frame.width));
        self.s.borrow().texture_size
    }
    fn set_async_update_texture(&self, (): (), update: bool) {
        self.in_mutex("async_update_texture");
        self.push(Event::SetUpdate(update));
        self.s.borrow_mut().update_texture = Some(update);
    }
}

fn seq(parts: &[&[Event]]) -> Vec<Event> {
    parts.concat()
}

/// The format of frame `id`, its own in every field.
fn format_of(id: u32) -> Format {
    Format {
        width: id,
        height: id + 100,
        format: 7,
        full_range: true,
        trc: 2,
    }
}

use Event::*;

/// The end of a tick with `frame` current and textures of another format.
fn refit(frame: u32) -> [Event; 11] {
    [
        Frame(Slot::Cur),
        FrameFormat(frame),
        TextureFormat,
        SetUpdate(true),
        Unlock,
        EnterContext,
        Lock,
        Frame(Slot::Cur),
        Unlock,
        TextureSize(frame),
        LeaveContext,
    ]
}

/// The accesses of `get_closest_frame()` up to the pacing, for `ids`
/// queued.
fn closest_reads(ids: &[u32]) -> Vec<Event> {
    let mut v = vec![Queued];
    for (i, &id) in ids.iter().enumerate() {
        v.push(QueuedFrame(i));
        v.push(Timestamp(id));
    }
    v.extend([LastFrameTs, LastSys, Unbuffered]);
    v
}

/// `filter_frame()` of a slot holding `frame`, the chain keeping it.
fn filter_kept(slot: Slot, frame: u32) -> [Event; 5] {
    [
        Frame(slot),
        AddRef(frame),
        Filter(frame),
        DropRef(frame),
        SetFrame(slot, Some(frame)),
    ]
}

// ---------------------------------------------------------------- closest

/// An empty queue: the pacing is not asked and nothing else is read; the
/// empty slot is still stored, and no texture size is set.
#[test]
fn empty_queue_takes_nothing() {
    let m = Model::new().with(|s| s.last_frame_ts = 1234);
    async_tick(&m, ());
    assert_eq!(
        m.events(),
        [
            FrameTime,
            Lock,
            Deinterlacing,
            Frame(Slot::Cur),
            Queued,
            SetFrame(Slot::Cur, None),
            SetLastSys(NOW),
            Frame(Slot::Cur),
            SetFrame(Slot::Cur, None),
            Frame(Slot::Cur),
            Unlock,
        ]
    );
    let s = m.s.borrow();
    assert_eq!(s.last_frame_ts, 1234);
    assert_eq!(s.last_sys_timestamp, NOW);
    assert_eq!(s.update_texture, None);
}

/// Unbuffered, after a frame was shown: the newest frame; the ones before
/// it are dropped off the front one at a time (the front read, erased,
/// then released).
#[test]
fn unbuffered_takes_the_newest() {
    let m = Model::new()
        .queue(&[(1, T + 1), (2, T + 2), (3, T + 3)])
        .with(|s| {
            s.unbuffered = true;
            s.last_frame_ts = T;
        });
    async_tick(&m, ());
    assert_eq!(
        m.events(),
        seq(&[
            &[FrameTime, Lock, Deinterlacing, Frame(Slot::Cur)],
            &closest_reads(&[1, 2, 3]),
            &[QueuedFrame(0), EraseFront, Remove(1)],
            &[QueuedFrame(0), EraseFront, Remove(2)],
            &[SetLastFrameTs(T + 3), QueuedFrame(0), EraseFront],
            &[SetFrame(Slot::Cur, Some(3)), SetLastSys(NOW)],
            &filter_kept(Slot::Cur, 3),
            &refit(3),
        ])
    );
    let s = m.s.borrow();
    assert!(s.queue.is_empty());
    assert_eq!(s.cur, Some(3));
    assert_eq!(s.frames[&3].1, 1);
    assert_eq!(s.update_texture, Some(true));
}

/// Buffered with no frame shown yet: the oldest, which seeds
/// `last_frame_ts`; the others stay queued.
#[test]
fn first_frame_is_the_oldest() {
    let m = Model::new().queue(&[(1, T + 1), (2, T + 2), (3, T + 3)]);
    m.s.borrow_mut().locked = true;
    assert_eq!(get_closest_frame(&m, (), &m.held(), NOW), Some(1));
    assert_eq!(
        m.events(),
        seq(&[
            &closest_reads(&[1, 2, 3]),
            &[SetLastFrameTs(T + 1), QueuedFrame(0), EraseFront],
        ])
    );
    assert_eq!(m.s.borrow().queue, [2, 3]);
}

/// Buffered, frames not due: nothing dropped or taken; `last_frame_ts`
/// moves on by the canvas time since the last tick, and the pacing sees
/// the stored `last_sys_timestamp`, not this tick's.
#[test]
fn frames_not_due_wait() {
    let m = Model::new()
        .queue(&[(1, T + SEC), (2, T + SEC + 100 * MS)])
        .with(|s| {
            s.last_frame_ts = T;
            s.locked = true;
        });
    assert_eq!(get_closest_frame(&m, (), &m.held(), NOW), None);
    assert_eq!(
        m.events(),
        seq(&[&closest_reads(&[1, 2]), &[SetLastFrameTs(T + 33 * MS)]])
    );
    assert_eq!(m.s.borrow().queue, [1, 2]);
}

/// Buffered, the clock past two frames: the first dropped, the second
/// taken, the one not due left.
#[test]
fn passed_frames_are_dropped() {
    let m = Model::new()
        .queue(&[(1, T - 100 * MS), (2, T - 50 * MS), (3, T + 500 * MS)])
        .with(|s| {
            s.last_frame_ts = T;
            s.locked = true;
        });
    assert_eq!(get_closest_frame(&m, (), &m.held(), NOW), Some(2));
    assert_eq!(
        m.events(),
        seq(&[
            &closest_reads(&[1, 2, 3]),
            &[QueuedFrame(0), EraseFront, Remove(1)],
            &[SetLastFrameTs(T + 33 * MS), QueuedFrame(0), EraseFront],
        ])
    );
    assert_eq!(m.s.borrow().queue, [3]);
}

/// A timestamp jump: the front frame, the new clock.
#[test]
fn a_jump_takes_the_front() {
    let m = Model::new()
        .queue(&[(1, T + 10 * SEC), (2, T + 10 * SEC + 100 * MS)])
        .with(|s| {
            s.last_frame_ts = T;
            s.locked = true;
        });
    assert_eq!(get_closest_frame(&m, (), &m.held(), NOW), Some(1));
    assert_eq!(m.s.borrow().last_frame_ts, T + 10 * SEC);
    assert_eq!(m.s.borrow().queue, [2]);
}

/// The frame held from the tick before is read for the check and again
/// for the release, then the slot is cleared, before the queue is read.
#[test]
fn held_frame_is_released_first() {
    let m = Model::new().frame(9, T).queue(&[(1, T + 1)]).with(|s| {
        s.cur = Some(9);
        s.unbuffered = true;
    });
    async_tick(&m, ());
    let events = m.events();
    assert_eq!(
        events[..8],
        [
            FrameTime,
            Lock,
            Deinterlacing,
            Frame(Slot::Cur),
            Frame(Slot::Cur),
            Remove(9),
            SetFrame(Slot::Cur, None),
            Queued,
        ]
    );
    assert_eq!(m.s.borrow().cur, Some(1));
}

/// More than `MAX_ASYNC_FRAMES` queued (the heap copy): every timestamp is
/// read and the pacing sees them all; exactly `MAX_ASYNC_FRAMES` and one
/// fewer go on the stack and read the same way.
#[test]
fn every_queued_timestamp_is_read_past_the_stack_array() {
    for n in [
        MAX_ASYNC_FRAMES - 1,
        MAX_ASYNC_FRAMES,
        MAX_ASYNC_FRAMES + 1,
        64,
    ] {
        let frames: Vec<(u32, u64)> = (0..n)
            .map(|i| (u32::try_from(i).unwrap() + 1, T + u64::try_from(i).unwrap()))
            .collect();
        let ids: Vec<u32> = frames.iter().map(|f| f.0).collect();
        let m = Model::new().queue(&frames).with(|s| {
            s.unbuffered = true;
            s.last_frame_ts = T;
            s.locked = true;
        });
        let last = *ids.last().unwrap();
        assert_eq!(get_closest_frame(&m, (), &m.held(), NOW), Some(last), "{n}");
        let events = m.events();
        assert_eq!(
            events[..closest_reads(&ids).len()],
            closest_reads(&ids),
            "{n}"
        );
        let removed: Vec<u32> = events
            .iter()
            .filter_map(|e| match e {
                Remove(id) => Some(*id),
                _ => None,
            })
            .collect();
        assert_eq!(removed, ids[..n - 1], "{n}");
        assert_eq!(
            m.s.borrow().last_frame_ts,
            T + u64::try_from(n - 1).unwrap()
        );
    }
}

/// The canvas time is read once, before the lock; the pacing gets it, and
/// `last_sys_timestamp` stores it after the frame is picked.
#[test]
fn the_frame_time_is_read_once_before_the_lock() {
    let m = Model::new().queue(&[(1, T + 1)]);
    async_tick(&m, ());
    let events = m.events();
    assert_eq!(events.iter().filter(|e| **e == FrameTime).count(), 1);
    assert_eq!(events[0], FrameTime);
    let set_last = events.iter().position(|e| *e == SetLastSys(NOW)).unwrap();
    let set_cur = events
        .iter()
        .position(|e| *e == SetFrame(Slot::Cur, Some(1)))
        .unwrap();
    assert!(set_cur < set_last);
}

// ---------------------------------------------------------------- filters

/// A replacement becomes the slot's frame; the reference taken for the
/// walk is dropped from the replacement, not from the frame passed in.
#[test]
fn a_replacement_loses_the_reference() {
    let m = Model::new().frame(1, T).frame(50, T + 50).with(|s| {
        s.cur = Some(1);
        s.chain.insert(1, Chain::Other(50));
        s.locked = true;
    });
    filter_frame(&m, (), &m.held(), Slot::Cur);
    assert_eq!(
        m.events(),
        [
            Frame(Slot::Cur),
            AddRef(1),
            Filter(1),
            DropRef(50),
            SetFrame(Slot::Cur, Some(50)),
        ]
    );
    assert_eq!(m.refs(1), 2);
    assert_eq!(m.refs(50), 0);
}

/// A NULL from the chain: the slot is cleared and the frame passed in
/// keeps the reference taken for the walk.
#[test]
fn a_null_keeps_the_reference() {
    let m = Model::new().frame(1, T).with(|s| {
        s.prev = Some(1);
        s.chain.insert(1, Chain::Null);
        s.locked = true;
    });
    filter_frame(&m, (), &m.held(), Slot::Prev);
    assert_eq!(
        m.events(),
        [
            Frame(Slot::Prev),
            AddRef(1),
            Filter(1),
            SetFrame(Slot::Prev, None),
        ]
    );
    assert_eq!(m.refs(1), 2);
    assert_eq!(m.s.borrow().prev, None);
}

/// An empty slot: no reference, no walk, and NULL is stored again.
#[test]
fn an_empty_slot_is_stored_again() {
    let m = Model::new().with(|s| s.locked = true);
    filter_frame(&m, (), &m.held(), Slot::Cur);
    assert_eq!(m.events(), [Frame(Slot::Cur), SetFrame(Slot::Cur, None)]);
}

/// A dropped current frame: no texture size, `async_update_texture`
/// untouched.
#[test]
fn no_texture_size_without_a_frame_left() {
    let m = Model::new().queue(&[(1, T + 1)]).with(|s| {
        s.chain.insert(1, Chain::Null);
    });
    async_tick(&m, ());
    let events = m.events();
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, TextureSize(_) | EnterContext))
    );
    assert_eq!(m.s.borrow().update_texture, None);
    assert_eq!(events[events.len() - 2..], [Frame(Slot::Cur), Unlock]);
}

/// `set_async_texture_size()` gets the frame left after the filters, and
/// a false result takes `async_update_texture` back, under the lock and
/// before graphics is left.
#[test]
fn a_failed_texture_size_takes_the_update_back() {
    let m = Model::new()
        .frame(50, T + 50)
        .queue(&[(1, T + 1)])
        .with(|s| {
            s.chain.insert(1, Chain::Other(50));
            s.texture_size = false;
        });
    async_tick(&m, ());
    let events = m.events();
    assert_eq!(
        events[events.len() - 14..],
        seq(&[
            &refit(50)[..10],
            &[Lock, SetUpdate(false), Unlock, LeaveContext],
        ])
    );
    assert_eq!(m.s.borrow().update_texture, Some(false));
}

/// Textures of the frame's format: graphics is not entered.
#[test]
fn textures_that_fit_need_no_graphics() {
    let m = Model::new()
        .queue(&[(1, T + 1)])
        .with(|s| s.textures_fit = Some(1));
    async_tick(&m, ());
    let events = m.events();
    assert_eq!(events[events.len() - 5..], refit(1)[..5]);
    assert_eq!(m.s.borrow().update_texture, Some(true));
}

/// A draw on another thread gets graphics first: it has taken the frame and
/// fitted the textures, which the tick then leaves alone (#7690).
#[test]
fn a_draw_that_came_first_keeps_its_textures() {
    let m = Model::new().queue(&[(1, T + 1)]).with(|s| {
        s.draw_first = true;
        s.texture_size = false;
    });
    async_tick(&m, ());
    let events = m.events();
    assert_eq!(
        events[events.len() - 10..],
        seq(&[&refit(1)[..9], &[LeaveContext]])
    );
    assert_eq!(m.s.borrow().update_texture, Some(false));
}

// ---------------------------------------------------------------- deinterlace

/// Deinterlacing: `deinterlace_process_last_frame()` with the tick's time
/// picks the frames (the queue and the current frame are not touched
/// here), then the previous frame goes through the filters before the
/// current one.
#[test]
fn deinterlacing_filters_prev_then_cur() {
    let m = Model::new().frame(1, T + 1).frame(2, T + 2).with(|s| {
        s.deinterlacing = true;
        s.deinterlace = Deinterlace {
            prev: Some(1),
            cur: Some(2),
            mode_after: None,
        };
    });
    async_tick(&m, ());
    assert_eq!(
        m.events(),
        seq(&[
            &[FrameTime, Lock, Deinterlacing, ProcessLast(NOW)],
            &[SetLastSys(NOW)],
            &filter_kept(Slot::Prev, 1),
            &filter_kept(Slot::Cur, 2),
            &refit(2),
        ])
    );
}

/// #7385: another thread can switch the mode during a tick
/// (`obs_source_set_deinterlace_mode()` does not take `async_mutex`). The
/// tick reads it once, so both steps follow the same mode: a switch off
/// still filters the previous frame, and a switch on leaves it alone.
#[test]
fn both_steps_follow_the_mode_the_tick_began_with() {
    let m = Model::new().frame(1, T + 1).frame(2, T + 2).with(|s| {
        s.deinterlacing = true;
        s.deinterlace = Deinterlace {
            prev: Some(1),
            cur: Some(2),
            mode_after: Some(false),
        };
    });
    async_tick(&m, ());
    let events = m.events();
    assert_eq!(events.iter().filter(|e| **e == Deinterlacing).count(), 1);
    let prev_filter = events.iter().position(|e| *e == Filter(1)).unwrap();
    assert!(events[prev_filter..].contains(&Filter(2)));

    let m = Model::new().frame(9, T).frame(5, T + 5).with(|s| {
        s.cur = Some(9);
        s.prev = Some(5);
        s.remove_sets_mode = Some(true);
    });
    async_tick(&m, ());
    let events = m.events();
    assert_eq!(events.iter().filter(|e| **e == Deinterlacing).count(), 1);
    assert!(events.contains(&Remove(9)));
    assert!(!events.contains(&Filter(5)));
    assert_eq!(m.s.borrow().prev, Some(5));
}

/// Without deinterlacing, `prev_async_frame` is neither read nor written.
#[test]
fn without_deinterlacing_prev_is_left_alone() {
    let m = Model::new().frame(5, T + 5).queue(&[(1, T + 1)]).with(|s| {
        s.prev = Some(5);
        s.unbuffered = true;
    });
    async_tick(&m, ());
    let events = m.events();
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Frame(Slot::Prev) | SetFrame(Slot::Prev, _)))
    );
    assert_eq!(m.s.borrow().prev, Some(5));
    assert_eq!(m.refs(5), 1);
}

/// The source profiler's counters (#5992): each pacing gives the queue it
/// saw and the frames it dropped, an empty queue too.
#[test]
fn pacing_counts_the_queue_and_its_drops_for_the_profiler() {
    let m = Model::new()
        .queue(&[(1, T - 100 * MS), (2, T - 50 * MS), (3, T + 500 * MS)])
        .with(|s| {
            s.last_frame_ts = T;
            s.locked = true;
        });
    assert_eq!(get_closest_frame(&m, (), &m.held(), NOW), Some(2));
    assert_eq!(m.s.borrow().counted, [(3, 1)]);

    let m = Model::new().with(|s| s.locked = true);
    assert_eq!(get_closest_frame(&m, (), &m.held(), NOW), None);
    assert_eq!(m.s.borrow().counted, [(0, 0)]);
}
