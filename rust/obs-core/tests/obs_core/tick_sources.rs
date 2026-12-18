//! Safe tick_sources behavior and lock discipline (single-threaded).
use obs_core::tick_sources::{self, Tick};

const BITS: u32 = 0x3fc0_0000; // 1.5f32

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    Unlocked,
    Draw,
    Sources,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Event {
    Timing(u64, u64, u64),
    LockDraw,
    Callbacks(u32),
    UnlockDraw,
    Clear,
    LockSources,
    First(Option<u32>),
    Removed(u32, bool),
    GetRef(u32, Option<u32>),
    Push(u32),
    Next(u32, Option<u32>),
    UnlockSources,
    SnapshotLen(usize),
    SnapshotAt(usize, Option<u32>),
    ProfilerStart(u64),
    VideoTick(u32, u32),
    ProfilerEnd(u32, u64),
    Release(u32),
}

struct Fake {
    scope: Scope,
    events: Vec<Event>,
    seconds_bits: u32,
    first: Option<u32>,
    next: [Option<u32>; 16],
    snapshot: Vec<u32>,
    removed_snapshot: u32,
    removed_tick: u32,
    get_ref_null: u32,
    remove_on_tick: Option<u32>,
    remove_target: u32,
    shrink_on_tick: Option<u32>,
    shrink_to: usize,
    profiler_on: bool,
    profiler_next: u64,
    refs: [i32; 16],
}

impl Fake {
    fn new() -> Self {
        Self {
            scope: Scope::Unlocked,
            events: Vec::new(),
            seconds_bits: BITS,
            first: None,
            next: [None; 16],
            snapshot: Vec::new(),
            removed_snapshot: 0,
            removed_tick: 0,
            get_ref_null: 0,
            remove_on_tick: None,
            remove_target: 0,
            shrink_on_tick: None,
            shrink_to: 0,
            profiler_on: false,
            profiler_next: 100,
            refs: [0; 16],
        }
    }

    fn chain(&mut self, ids: &[u32]) {
        self.first = ids.first().copied();
        self.next = [None; 16];
        for pair in ids.windows(2) {
            self.next[pair[0] as usize] = Some(pair[1]);
        }
    }

    fn bit(mask: u32, id: u32) -> bool {
        assert!((id as usize) < 16);
        (mask & (1u32 << id)) != 0
    }

    fn run(&mut self, cur_time: u64, last_time: u64, interval_ns: u64) -> u64 {
        tick_sources::tick(self, cur_time, last_time, interval_ns)
    }

    fn index_of(&self, event: &Event) -> usize {
        self.events
            .iter()
            .position(|e| e == event)
            .unwrap_or_else(|| panic!("missing {event:?}"))
    }

    fn count(&self, pred: impl Fn(&Event) -> bool) -> usize {
        self.events.iter().filter(|e| pred(e)).count()
    }
}

impl Tick for Fake {
    type Source = u32;

    fn frame_seconds(&mut self, cur_time: u64, last_time: u64, interval_ns: u64) -> f32 {
        assert_eq!(self.scope, Scope::Unlocked);
        self.events
            .push(Event::Timing(cur_time, last_time, interval_ns));
        f32::from_bits(self.seconds_bits)
    }

    fn lock_draw_callbacks(&mut self) {
        assert_eq!(self.scope, Scope::Unlocked);
        self.scope = Scope::Draw;
        self.events.push(Event::LockDraw);
    }

    fn call_tick_callbacks(&mut self, seconds: f32) {
        assert_eq!(self.scope, Scope::Draw);
        self.events.push(Event::Callbacks(seconds.to_bits()));
    }

    fn unlock_draw_callbacks(&mut self) {
        assert_eq!(self.scope, Scope::Draw);
        self.scope = Scope::Unlocked;
        self.events.push(Event::UnlockDraw);
    }

    fn clear_snapshot(&mut self) {
        assert_eq!(self.scope, Scope::Unlocked);
        self.events.push(Event::Clear);
        self.snapshot.clear();
    }

    fn lock_sources(&mut self) {
        assert_eq!(self.scope, Scope::Unlocked);
        self.scope = Scope::Sources;
        self.events.push(Event::LockSources);
    }

    fn first_source(&mut self) -> Option<Self::Source> {
        assert_eq!(self.scope, Scope::Sources);
        self.events.push(Event::First(self.first));
        self.first
    }

    fn removed(&mut self, source: Self::Source) -> bool {
        let mask = match self.scope {
            Scope::Sources => self.removed_snapshot,
            Scope::Unlocked => self.removed_tick,
            Scope::Draw => panic!("removed() called under the draw lock"),
        };
        let removed = Self::bit(mask, source);
        self.events.push(Event::Removed(source, removed));
        removed
    }

    fn get_ref(&mut self, source: Self::Source) -> Option<Self::Source> {
        assert_eq!(self.scope, Scope::Sources);
        let result = if Self::bit(self.get_ref_null, source) {
            None
        } else {
            self.refs[source as usize] += 1;
            Some(source)
        };
        self.events.push(Event::GetRef(source, result));
        result
    }

    fn push_snapshot(&mut self, source: Self::Source) {
        assert_eq!(self.scope, Scope::Sources);
        self.snapshot.push(source);
        self.events.push(Event::Push(source));
    }

    fn next_source(&mut self, source: Self::Source) -> Option<Self::Source> {
        assert_eq!(self.scope, Scope::Sources);
        let next = self.next[source as usize];
        self.events.push(Event::Next(source, next));
        next
    }

    fn unlock_sources(&mut self) {
        assert_eq!(self.scope, Scope::Sources);
        self.scope = Scope::Unlocked;
        self.events.push(Event::UnlockSources);
    }

    fn snapshot_len(&mut self) -> usize {
        assert_eq!(self.scope, Scope::Unlocked);
        let len = self.snapshot.len();
        self.events.push(Event::SnapshotLen(len));
        len
    }

    fn snapshot_at(&mut self, index: usize) -> Option<Self::Source> {
        assert_eq!(self.scope, Scope::Unlocked);
        let value = self.snapshot.get(index).copied();
        self.events.push(Event::SnapshotAt(index, value));
        value
    }

    fn profiler_start(&mut self) -> u64 {
        assert_eq!(self.scope, Scope::Unlocked);
        let start = if self.profiler_on {
            let token = self.profiler_next;
            self.profiler_next += 1;
            token
        } else {
            0
        };
        self.events.push(Event::ProfilerStart(start));
        start
    }

    fn video_tick(&mut self, source: Self::Source, seconds: f32) {
        assert_eq!(self.scope, Scope::Unlocked);
        self.events
            .push(Event::VideoTick(source, seconds.to_bits()));
        if self.remove_on_tick == Some(source) {
            assert!((self.remove_target as usize) < 16);
            let bit = 1u32 << self.remove_target;
            self.removed_tick |= bit;
            self.removed_snapshot |= bit;
        }
        if self.shrink_on_tick == Some(source) && self.shrink_to <= self.snapshot.len() {
            self.snapshot.truncate(self.shrink_to);
        }
    }

    fn profiler_end(&mut self, source: Self::Source, start: u64) {
        assert_eq!(self.scope, Scope::Unlocked);
        self.events.push(Event::ProfilerEnd(source, start));
    }

    fn release(&mut self, source: Self::Source) {
        assert_eq!(self.scope, Scope::Unlocked);
        assert!(self.refs[source as usize] > 0, "release without reference");
        self.refs[source as usize] -= 1;
        self.events.push(Event::Release(source));
    }
}

#[test]
fn empty_source_list_clears_snapshot_and_returns_cur_time() {
    let mut fake = Fake::new();
    fake.snapshot = vec![9, 8];
    assert_eq!(fake.run(10, 4, 1000), 10);
    assert!(fake.snapshot.is_empty());
    assert_eq!(fake.scope, Scope::Unlocked);
    assert_eq!(
        fake.events,
        vec![
            Event::Timing(10, 4, 1000),
            Event::LockDraw,
            Event::Callbacks(BITS),
            Event::UnlockDraw,
            Event::Clear,
            Event::LockSources,
            Event::First(None),
            Event::UnlockSources,
            Event::SnapshotLen(0),
        ]
    );
}

#[test]
fn snapshot_walk_and_tick_order_with_ref_pairing_and_profiler() {
    let mut fake = Fake::new();
    fake.chain(&[3, 1, 2]);
    fake.profiler_on = true;
    assert_eq!(fake.run(20, 10, 500), 20);
    assert_eq!(fake.snapshot, vec![3, 1, 2]);
    assert_eq!(fake.refs, [0; 16]);
    assert_eq!(fake.scope, Scope::Unlocked);
    assert_eq!(
        fake.events,
        vec![
            Event::Timing(20, 10, 500),
            Event::LockDraw,
            Event::Callbacks(BITS),
            Event::UnlockDraw,
            Event::Clear,
            Event::LockSources,
            Event::First(Some(3)),
            Event::Removed(3, false),
            Event::GetRef(3, Some(3)),
            Event::Push(3),
            Event::Next(3, Some(1)),
            Event::Removed(1, false),
            Event::GetRef(1, Some(1)),
            Event::Push(1),
            Event::Next(1, Some(2)),
            Event::Removed(2, false),
            Event::GetRef(2, Some(2)),
            Event::Push(2),
            Event::Next(2, None),
            Event::UnlockSources,
            Event::SnapshotLen(3),
            Event::SnapshotAt(0, Some(3)),
            Event::Removed(3, false),
            Event::ProfilerStart(100),
            Event::VideoTick(3, BITS),
            Event::ProfilerEnd(3, 100),
            Event::Release(3),
            Event::SnapshotLen(3),
            Event::SnapshotAt(1, Some(1)),
            Event::Removed(1, false),
            Event::ProfilerStart(101),
            Event::VideoTick(1, BITS),
            Event::ProfilerEnd(1, 101),
            Event::Release(1),
            Event::SnapshotLen(3),
            Event::SnapshotAt(2, Some(2)),
            Event::Removed(2, false),
            Event::ProfilerStart(102),
            Event::VideoTick(2, BITS),
            Event::ProfilerEnd(2, 102),
            Event::Release(2),
            Event::SnapshotLen(3),
        ]
    );
}

#[test]
fn removed_before_snapshot_is_skipped_without_get_ref() {
    let mut fake = Fake::new();
    fake.chain(&[1, 2, 3, 4]);
    fake.removed_snapshot = (1u32 << 1) | (1u32 << 3);
    assert_eq!(fake.run(7, 0, 100), 7);
    assert_eq!(fake.snapshot, vec![2, 4]);
    assert_eq!(fake.refs, [0; 16]);
    assert_eq!(
        fake.count(|e| matches!(
            e,
            Event::GetRef(1, _) | Event::GetRef(3, _) | Event::Push(1) | Event::Push(3)
        )),
        0
    );
    assert!(fake.events.contains(&Event::Next(1, Some(2))));
    assert!(fake.events.contains(&Event::Next(3, Some(4))));
    assert!(fake.events.contains(&Event::Removed(1, true)));
    assert!(fake.events.contains(&Event::Removed(3, true)));
    assert!(fake.events.contains(&Event::VideoTick(2, BITS)));
    assert!(fake.events.contains(&Event::VideoTick(4, BITS)));
    assert_eq!(fake.count(|e| matches!(e, Event::Release(_))), 2);
}

#[test]
fn removed_after_snapshot_is_released_without_tick() {
    let mut fake = Fake::new();
    fake.chain(&[1, 2, 3]);
    fake.removed_tick = 1u32 << 2;
    assert_eq!(fake.run(8, 0, 100), 8);
    assert_eq!(fake.snapshot, vec![1, 2, 3]);
    assert_eq!(fake.refs, [0; 16]);
    assert!(fake.events.contains(&Event::GetRef(2, Some(2))));
    assert!(fake.events.contains(&Event::Push(2)));
    assert!(fake.events.contains(&Event::Removed(2, true)));
    assert!(!fake.events.contains(&Event::VideoTick(2, BITS)));
    assert_eq!(fake.count(|e| matches!(e, Event::ProfilerStart(_))), 2);
    assert_eq!(fake.count(|e| matches!(e, Event::Release(_))), 3);
    assert!(fake.events.contains(&Event::Release(2)));
    let removed_at = fake.index_of(&Event::Removed(2, true));
    let release_at = fake.index_of(&Event::Release(2));
    assert!(removed_at < release_at);
}

#[test]
fn source_removed_by_earlier_tick_skips_tick_but_is_released() {
    let mut fake = Fake::new();
    fake.chain(&[1, 2, 3, 4]);
    fake.profiler_on = true;
    fake.remove_on_tick = Some(1);
    fake.remove_target = 3;
    assert_eq!(fake.run(9, 0, 100), 9);
    assert_eq!(fake.snapshot, vec![1, 2, 3, 4]);
    assert_eq!(fake.refs, [0; 16]);
    assert!(fake.events.contains(&Event::VideoTick(1, BITS)));
    assert!(fake.events.contains(&Event::VideoTick(2, BITS)));
    assert!(!fake.events.contains(&Event::VideoTick(3, BITS)));
    assert!(fake.events.contains(&Event::Removed(3, true)));
    assert!(fake.events.contains(&Event::Release(3)));
    assert!(fake.events.contains(&Event::ProfilerStart(102)));
    assert!(fake.events.contains(&Event::VideoTick(4, BITS)));
    assert!(fake.events.contains(&Event::ProfilerEnd(4, 102)));
    assert!(fake.events.contains(&Event::ProfilerEnd(1, 100)));
    assert!(fake.events.contains(&Event::ProfilerEnd(2, 101)));
    assert_eq!(fake.count(|e| matches!(e, Event::ProfilerStart(_))), 3);
}

#[test]
fn get_ref_null_is_skipped_and_walk_continues() {
    let mut fake = Fake::new();
    fake.chain(&[1, 2, 3]);
    fake.get_ref_null = 1u32 << 2;
    assert_eq!(fake.run(11, 3, 1000), 11);
    assert_eq!(fake.snapshot, vec![1, 3]);
    assert_eq!(fake.refs, [0; 16]);
    assert!(fake.events.contains(&Event::GetRef(2, None)));
    assert!(!fake.events.contains(&Event::Push(2)));
    assert!(!fake.events.contains(&Event::Release(2)));
    assert!(fake.events.contains(&Event::Next(2, Some(3))));
    assert!(fake.events.contains(&Event::VideoTick(1, BITS)));
    assert!(fake.events.contains(&Event::VideoTick(3, BITS)));
}

#[test]
fn profiler_off_calls_both_hooks_with_zero_start() {
    let mut fake = Fake::new();
    fake.chain(&[1, 2]);
    fake.profiler_on = false;
    assert_eq!(fake.run(12, 6, 100), 12);
    assert_eq!(fake.profiler_next, 100);
    let ticks: Vec<(u32, usize)> = fake
        .events
        .iter()
        .enumerate()
        .filter_map(|(index, event)| match event {
            Event::VideoTick(id, bits) => {
                assert_eq!(*bits, BITS);
                Some((*id, index))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        ticks.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        vec![1, 2]
    );
    for (id, index) in ticks {
        assert_eq!(fake.events[index - 1], Event::ProfilerStart(0));
        assert_eq!(fake.events[index + 1], Event::ProfilerEnd(id, 0));
        assert_eq!(fake.events[index + 2], Event::Release(id));
    }
}

#[test]
fn lock_scope_is_callbacks_under_draw_and_snapshot_under_sources_only() {
    let mut fake = Fake::new();
    fake.chain(&[1, 2]);
    fake.profiler_on = true;
    assert_eq!(fake.run(13, 4, 100), 13);
    assert_eq!(fake.scope, Scope::Unlocked);
    let lock_draw = fake.index_of(&Event::LockDraw);
    let callbacks = fake.index_of(&Event::Callbacks(BITS));
    let unlock_draw = fake.index_of(&Event::UnlockDraw);
    let clear = fake.index_of(&Event::Clear);
    let lock_sources = fake.index_of(&Event::LockSources);
    let unlock_sources = fake.index_of(&Event::UnlockSources);
    let first_tick = fake.index_of(&Event::SnapshotLen(2));
    let last_release = fake.index_of(&Event::Release(2));
    assert_eq!(callbacks, lock_draw + 1);
    assert_eq!(unlock_draw, lock_draw + 2);
    assert!(unlock_draw < clear && clear < lock_sources);
    assert!(lock_sources < unlock_sources && unlock_sources < first_tick);
    assert!(first_tick < last_release);
    assert!(!fake.events[first_tick..].iter().any(|e| matches!(
        e,
        Event::LockDraw | Event::UnlockDraw | Event::LockSources | Event::UnlockSources
    )));
    let first = fake.index_of(&Event::GetRef(1, Some(1)));
    let last = fake.index_of(&Event::GetRef(2, Some(2)));
    assert!(lock_sources < first && first < last && last < unlock_sources);
}

#[test]
fn snapshot_is_cleared_at_start_and_retained_across_frames() {
    let mut fake = Fake::new();
    fake.chain(&[1, 2]);
    fake.profiler_on = true;
    assert_eq!(fake.run(25, 0, 100), 25);
    assert_eq!(fake.snapshot, vec![1, 2]);
    assert_eq!(fake.refs, [0; 16]);
    assert_eq!(fake.profiler_next, 102);
    let first_len = fake.events.len();
    fake.chain(&[3]);
    assert_eq!(fake.run(26, 25, 100), 26);
    assert_eq!(fake.snapshot, vec![3]);
    assert_eq!(fake.refs, [0; 16]);
    assert_eq!(fake.profiler_next, 103);
    assert!(fake.events[first_len..].contains(&Event::Clear));
    assert!(fake.events[first_len..].contains(&Event::ProfilerStart(102)));
    assert!(fake.events[first_len..].contains(&Event::ProfilerEnd(3, 102)));
    assert!(fake.events[first_len..].contains(&Event::VideoTick(3, BITS)));
}

#[test]
fn returns_cur_time_exactly_including_u64_max() {
    for cur in [0u64, 1, 0xfeed_face_cafe_beef, u64::MAX] {
        let mut fake = Fake::new();
        let last_time = cur.wrapping_sub(99);
        let interval_ns = 77;
        assert_eq!(fake.run(cur, last_time, interval_ns), cur);
        assert_eq!(fake.events[0], Event::Timing(cur, last_time, interval_ns));
    }
}

#[test]
fn seconds_bits_are_passed_unchanged_including_negative_zero_and_nan_payload() {
    for bits in [0x8000_0000u32, 0x7fc1_2345, BITS] {
        let mut fake = Fake::new();
        fake.chain(&[1]);
        fake.seconds_bits = bits;
        fake.profiler_on = true;
        assert_eq!(fake.run(30, 20, 10), 30);
        assert!(fake.events.contains(&Event::Callbacks(bits)));
        assert!(fake.events.contains(&Event::VideoTick(1, bits)));
        assert_eq!(fake.refs, [0; 16]);
    }
}

#[test]
fn shrink_during_tick_rereads_snapshot_len_every_iteration() {
    let mut fake = Fake::new();
    fake.chain(&[1, 2, 3, 4]);
    fake.profiler_on = true;
    fake.shrink_on_tick = Some(1);
    fake.shrink_to = 2;
    assert_eq!(fake.run(40, 0, 100), 40);
    assert_eq!(fake.snapshot, vec![1, 2]);
    assert_eq!(fake.refs[1], 0);
    assert_eq!(fake.refs[2], 0);
    assert_eq!(fake.refs[3], 1);
    assert_eq!(fake.refs[4], 1);
    let lens: Vec<usize> = fake
        .events
        .iter()
        .filter_map(|e| match e {
            Event::SnapshotLen(n) => Some(*n),
            _ => None,
        })
        .collect();
    assert_eq!(lens, vec![4, 2, 2]);
    let ats: Vec<usize> = fake
        .events
        .iter()
        .filter_map(|e| match e {
            Event::SnapshotAt(i, _) => Some(*i),
            _ => None,
        })
        .collect();
    assert_eq!(ats, vec![0, 1]);
    assert!(!fake.events.contains(&Event::VideoTick(3, BITS)));
    assert!(!fake.events.contains(&Event::Release(3)));
    assert!(!fake.events.contains(&Event::VideoTick(4, BITS)));
    assert!(!fake.events.contains(&Event::Release(4)));
}
