//! The extracted C body and the safe Rust pass over the same scripted
//! `struct obs_core_data` fixture. The fixture has a real `sources_to_tick`
//! darray, a real uuid chain and real pthread mutexes; every external call is
//! a recording double. Both sides record the same call trace, the phase each
//! removal check saw, the final snapshot, references, removal mask, and lock
//! depth. The FFI shim is not used here: it resolves the live global core, not
//! this synthetic fixture.
use obs_core::tick_sources::{self, Tick};
use proptest::prelude::*;
use std::ffi::c_void;

const TIMING: u32 = 1;
const LOCK_DRAW: u32 = 2;
const CALLBACKS: u32 = 3;
const UNLOCK_DRAW: u32 = 4;
const CLEAR: u32 = 5;
const LOCK_SOURCES: u32 = 6;
const REMOVED: u32 = 7;
const GET_REF: u32 = 8;
const PUSH: u32 = 9;
const UNLOCK_SOURCES: u32 = 10;
const PROFILER_START: u32 = 11;
const VIDEO_TICK: u32 = 12;
const PROFILER_END: u32 = 13;
const RELEASE: u32 = 14;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Event {
    code: u32,
    a: u32,
    b: u32,
    x: u64,
    y: u64,
    z: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Observed {
    result: u64,
    trace: Vec<Event>,
    snapshot: Vec<i32>,
    refs: Vec<i32>,
    removed_tick: u32,
    overflow: bool,
    bad: bool,
    draw_depth: u32,
    sources_depth: u32,
}

#[derive(Clone, Debug)]
struct Script {
    chain: Vec<u32>,
    stale: Vec<u32>,
    cur_time: u64,
    last_time: u64,
    interval_ns: u64,
    seconds_bits: u32,
    removed_snapshot: u32,
    removed_tick: u32,
    get_ref_null: u32,
    remove_on_tick: Option<u32>,
    remove_target: u32,
    shrink_on_tick: Option<u32>,
    shrink_to: u32,
    profiler: bool,
}

impl Script {
    fn base(chain: &[u32]) -> Self {
        Self {
            chain: chain.to_vec(),
            stale: Vec::new(),
            cur_time: 10,
            last_time: 0,
            interval_ns: 1,
            seconds_bits: 0x3fc0_0000,
            removed_snapshot: 0,
            removed_tick: 0,
            get_ref_null: 0,
            remove_on_tick: None,
            remove_target: 0,
            shrink_on_tick: None,
            shrink_to: 0,
            profiler: false,
        }
    }
}

unsafe extern "C" {
    fn oracle_vts_new() -> *mut c_void;
    fn oracle_vts_free(fixture: *mut c_void);
    fn oracle_vts_set_chain(fixture: *mut c_void, ids: *const u32, count: usize);
    fn oracle_vts_set_snapshot(fixture: *mut c_void, ids: *const u32, count: usize);
    fn oracle_vts_set_removed(fixture: *mut c_void, snapshot: u32, tick: u32);
    fn oracle_vts_set_get_ref_null(fixture: *mut c_void, mask: u32);
    fn oracle_vts_set_remove_on_tick(fixture: *mut c_void, source: i32, target: u32);
    fn oracle_vts_set_shrink_on_tick(fixture: *mut c_void, source: i32, to: u32);
    fn oracle_vts_set_profiler(fixture: *mut c_void, on: bool);
    fn oracle_vts_set_seconds_bits(fixture: *mut c_void, bits: u32);
    fn oracle_vts_run(fixture: *mut c_void, cur_time: u64, last_time: u64, interval_ns: u64)
    -> u64;
    fn oracle_vts_trace_count(fixture: *mut c_void) -> usize;
    fn oracle_vts_trace_at(
        fixture: *mut c_void,
        index: usize,
        code: *mut u32,
        a: *mut u32,
        b: *mut u32,
        x: *mut u64,
        y: *mut u64,
        z: *mut u64,
    ) -> bool;
    fn oracle_vts_overflow(fixture: *mut c_void) -> bool;
    fn oracle_vts_bad(fixture: *mut c_void) -> bool;
    fn oracle_vts_snapshot_count(fixture: *mut c_void) -> usize;
    fn oracle_vts_snapshot_at(fixture: *mut c_void, index: usize) -> i32;
    fn oracle_vts_refs(fixture: *mut c_void, id: u32) -> i32;
    fn oracle_vts_removed_tick(fixture: *mut c_void) -> u32;
    fn oracle_vts_draw_depth(fixture: *mut c_void) -> u32;
    fn oracle_vts_sources_depth(fixture: *mut c_void) -> u32;
}

fn run_c(script: &Script) -> Observed {
    // SAFETY: the fixture is created and freed here; every pointer and count
    // comes from the slices above, and the C accessors bound-check indices.
    unsafe {
        let fixture = oracle_vts_new();
        assert!(!fixture.is_null());
        oracle_vts_set_chain(fixture, script.chain.as_ptr(), script.chain.len());
        oracle_vts_set_snapshot(fixture, script.stale.as_ptr(), script.stale.len());
        oracle_vts_set_removed(fixture, script.removed_snapshot, script.removed_tick);
        oracle_vts_set_get_ref_null(fixture, script.get_ref_null);
        oracle_vts_set_remove_on_tick(
            fixture,
            script.remove_on_tick.map_or(-1, |id| id as i32),
            script.remove_target,
        );
        oracle_vts_set_shrink_on_tick(
            fixture,
            script.shrink_on_tick.map_or(-1, |id| id as i32),
            script.shrink_to,
        );
        oracle_vts_set_profiler(fixture, script.profiler);
        oracle_vts_set_seconds_bits(fixture, script.seconds_bits);
        let result = oracle_vts_run(
            fixture,
            script.cur_time,
            script.last_time,
            script.interval_ns,
        );
        let mut trace = Vec::with_capacity(oracle_vts_trace_count(fixture));
        for index in 0..oracle_vts_trace_count(fixture) {
            let (mut code, mut a, mut b) = (0u32, 0u32, 0u32);
            let (mut x, mut y, mut z) = (0u64, 0u64, 0u64);
            assert!(oracle_vts_trace_at(
                fixture, index, &mut code, &mut a, &mut b, &mut x, &mut y, &mut z,
            ));
            trace.push(Event {
                code,
                a,
                b,
                x,
                y,
                z,
            });
        }
        let snapshot = (0..oracle_vts_snapshot_count(fixture))
            .map(|index| oracle_vts_snapshot_at(fixture, index))
            .collect();
        let refs = (0..16u32).map(|id| oracle_vts_refs(fixture, id)).collect();
        let observed = Observed {
            result,
            trace,
            snapshot,
            refs,
            removed_tick: oracle_vts_removed_tick(fixture),
            overflow: oracle_vts_overflow(fixture),
            bad: oracle_vts_bad(fixture),
            draw_depth: oracle_vts_draw_depth(fixture),
            sources_depth: oracle_vts_sources_depth(fixture),
        };
        oracle_vts_free(fixture);
        observed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    Unlocked,
    Draw,
    Sources,
}

struct Host {
    scope: Scope,
    trace: Vec<Event>,
    first: Option<u32>,
    next: [Option<u32>; 16],
    snapshot: Vec<u32>,
    removed_snapshot: u32,
    removed_tick: u32,
    get_ref_null: u32,
    remove_on_tick: Option<u32>,
    remove_target: u32,
    shrink_on_tick: Option<u32>,
    shrink_to: u32,
    remove_fired: bool,
    shrink_fired: bool,
    profiler: bool,
    profiler_next: u64,
    seconds_bits: u32,
    refs: [i32; 16],
    bad: bool,
}

impl Host {
    fn new(script: &Script) -> Self {
        let mut next = [None; 16];
        for pair in script.chain.windows(2) {
            next[pair[0] as usize] = Some(pair[1]);
        }
        Self {
            scope: Scope::Unlocked,
            trace: Vec::new(),
            first: script.chain.first().copied(),
            next,
            snapshot: script.stale.clone(),
            removed_snapshot: script.removed_snapshot,
            removed_tick: script.removed_tick,
            get_ref_null: script.get_ref_null,
            remove_on_tick: script.remove_on_tick,
            remove_target: script.remove_target,
            shrink_on_tick: script.shrink_on_tick,
            shrink_to: script.shrink_to,
            remove_fired: false,
            shrink_fired: false,
            profiler: script.profiler,
            profiler_next: 100,
            seconds_bits: script.seconds_bits,
            refs: [0; 16],
            bad: false,
        }
    }

    fn event(&mut self, code: u32) -> &mut Event {
        self.trace.push(Event {
            code,
            a: 0,
            b: 0,
            x: 0,
            y: 0,
            z: 0,
        });
        self.trace.last_mut().expect("just pushed")
    }

    fn run(&mut self, script: &Script) -> u64 {
        tick_sources::tick(self, script.cur_time, script.last_time, script.interval_ns)
    }

    fn bit(mask: u32, id: u32) -> bool {
        (mask & (1u32 << id)) != 0
    }

    fn observe(&self, result: u64) -> Observed {
        Observed {
            result,
            trace: self.trace.clone(),
            snapshot: self.snapshot.iter().map(|id| *id as i32).collect(),
            refs: self.refs.to_vec(),
            removed_tick: self.removed_tick,
            overflow: false,
            bad: self.bad,
            draw_depth: u32::from(self.scope == Scope::Draw),
            sources_depth: u32::from(self.scope == Scope::Sources),
        }
    }
}

impl Tick for Host {
    type Source = u32;

    fn frame_seconds(&mut self, cur_time: u64, last_time: u64, interval_ns: u64) -> f32 {
        assert_eq!(self.scope, Scope::Unlocked);
        let bits = self.seconds_bits;
        let event = self.event(TIMING);
        event.x = cur_time;
        event.y = last_time;
        event.z = interval_ns;
        f32::from_bits(bits)
    }

    fn lock_draw_callbacks(&mut self) {
        assert_eq!(self.scope, Scope::Unlocked);
        self.scope = Scope::Draw;
        self.event(LOCK_DRAW);
    }

    fn call_tick_callbacks(&mut self, seconds: f32) {
        assert_eq!(self.scope, Scope::Draw);
        let event = self.event(CALLBACKS);
        event.a = seconds.to_bits();
    }

    fn unlock_draw_callbacks(&mut self) {
        assert_eq!(self.scope, Scope::Draw);
        self.scope = Scope::Unlocked;
        self.event(UNLOCK_DRAW);
    }

    fn clear_snapshot(&mut self) {
        assert_eq!(self.scope, Scope::Unlocked);
        self.event(CLEAR);
        self.snapshot.clear();
    }

    fn lock_sources(&mut self) {
        assert_eq!(self.scope, Scope::Unlocked);
        self.scope = Scope::Sources;
        self.event(LOCK_SOURCES);
    }

    fn first_source(&mut self) -> Option<Self::Source> {
        assert_eq!(self.scope, Scope::Sources);
        self.first
    }

    fn removed(&mut self, source: Self::Source) -> bool {
        let mask = match self.scope {
            Scope::Sources => self.removed_snapshot,
            Scope::Unlocked => self.removed_tick,
            Scope::Draw => {
                self.bad = true;
                self.removed_tick
            }
        };
        let removed = Self::bit(mask, source);
        let event = self.event(REMOVED);
        event.a = source;
        event.b = u32::from(removed);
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
        let event = self.event(GET_REF);
        event.a = source;
        event.b = u32::from(result.is_some());
        result
    }

    fn push_snapshot(&mut self, source: Self::Source) {
        assert_eq!(self.scope, Scope::Sources);
        let event = self.event(PUSH);
        event.a = source;
        self.snapshot.push(source);
    }

    fn next_source(&mut self, source: Self::Source) -> Option<Self::Source> {
        assert_eq!(self.scope, Scope::Sources);
        self.next[source as usize]
    }

    fn unlock_sources(&mut self) {
        assert_eq!(self.scope, Scope::Sources);
        self.scope = Scope::Unlocked;
        self.event(UNLOCK_SOURCES);
    }

    fn snapshot_len(&mut self) -> usize {
        assert_eq!(self.scope, Scope::Unlocked);
        self.snapshot.len()
    }

    fn snapshot_at(&mut self, index: usize) -> Option<Self::Source> {
        assert_eq!(self.scope, Scope::Unlocked);
        self.snapshot.get(index).copied()
    }

    fn profiler_start(&mut self) -> u64 {
        assert_eq!(self.scope, Scope::Unlocked);
        let start = if self.profiler {
            let token = self.profiler_next;
            self.profiler_next += 1;
            token
        } else {
            0
        };
        let event = self.event(PROFILER_START);
        event.x = start;
        start
    }

    fn video_tick(&mut self, source: Self::Source, seconds: f32) {
        assert_eq!(self.scope, Scope::Unlocked);
        let bits = seconds.to_bits();
        let event = self.event(VIDEO_TICK);
        event.a = source;
        event.b = bits;
        if !self.remove_fired && self.remove_on_tick == Some(source) {
            self.remove_fired = true;
            if self.remove_target < 16 {
                let bit = 1u32 << self.remove_target;
                self.removed_tick |= bit;
                self.removed_snapshot |= bit;
            } else {
                self.bad = true;
            }
        }
        if !self.shrink_fired && self.shrink_on_tick == Some(source) {
            self.shrink_fired = true;
            if self.shrink_to as usize <= self.snapshot.len() {
                self.snapshot.truncate(self.shrink_to as usize);
            } else {
                self.bad = true;
            }
        }
    }

    fn profiler_end(&mut self, source: Self::Source, start: u64) {
        assert_eq!(self.scope, Scope::Unlocked);
        let event = self.event(PROFILER_END);
        event.a = source;
        event.x = start;
    }

    fn release(&mut self, source: Self::Source) {
        assert_eq!(self.scope, Scope::Unlocked);
        if self.refs[source as usize] <= 0 {
            self.bad = true;
        } else {
            self.refs[source as usize] -= 1;
        }
        let event = self.event(RELEASE);
        event.a = source;
    }
}

fn run_rust(script: &Script) -> Observed {
    let mut host = Host::new(script);
    let result = host.run(script);
    host.observe(result)
}

fn compare(script: &Script) -> Observed {
    let rust = run_rust(script);
    let c = run_c(script);
    assert_eq!(rust, c, "script {script:?}");
    assert!(!c.bad, "fixture marked bad: {script:?}");
    assert!(!c.overflow, "trace overflow: {script:?}");
    c
}

#[test]
fn empty_list_matches_original_c() {
    let mut script = Script::base(&[]);
    script.stale = vec![3, 4];
    let observed = compare(&script);
    assert!(observed.snapshot.is_empty());
    assert_eq!(
        observed
            .trace
            .iter()
            .map(|event| event.code)
            .collect::<Vec<_>>(),
        vec![
            TIMING,
            LOCK_DRAW,
            CALLBACKS,
            UNLOCK_DRAW,
            CLEAR,
            LOCK_SOURCES,
            UNLOCK_SOURCES,
        ]
    );
}

#[test]
fn snapshot_order_and_profiler_match_original_c() {
    let mut script = Script::base(&[3, 1, 2]);
    script.stale = vec![7];
    script.profiler = true;
    let observed = compare(&script);
    assert_eq!(observed.snapshot, vec![3, 1, 2]);
    assert_eq!(observed.refs, vec![0; 16]);
    let ticks: Vec<(u32, u32)> = observed
        .trace
        .iter()
        .filter(|event| event.code == VIDEO_TICK)
        .map(|event| (event.a, event.b))
        .collect();
    assert_eq!(
        ticks,
        vec![(3, 0x3fc0_0000), (1, 0x3fc0_0000), (2, 0x3fc0_0000)]
    );
    let starts: Vec<u64> = observed
        .trace
        .iter()
        .filter(|event| event.code == PROFILER_START)
        .map(|event| event.x)
        .collect();
    assert_eq!(starts, vec![100, 101, 102]);
    let ends: Vec<(u32, u64)> = observed
        .trace
        .iter()
        .filter(|event| event.code == PROFILER_END)
        .map(|event| (event.a, event.x))
        .collect();
    assert_eq!(ends, vec![(3, 100), (1, 101), (2, 102)]);
}

#[test]
fn removed_before_snapshot_matches_original_c() {
    let mut script = Script::base(&[1, 2, 3, 4]);
    script.removed_snapshot = (1u32 << 1) | (1u32 << 3);
    let observed = compare(&script);
    assert_eq!(observed.snapshot, vec![2, 4]);
    assert_eq!(observed.refs, vec![0; 16]);
    assert_eq!(
        observed
            .trace
            .iter()
            .filter(|event| event.code == GET_REF)
            .map(|event| event.a)
            .collect::<Vec<_>>(),
        vec![2, 4]
    );
    assert_eq!(
        observed
            .trace
            .iter()
            .filter(|event| event.code == RELEASE)
            .map(|event| event.a)
            .collect::<Vec<_>>(),
        vec![2, 4]
    );
    let removed: Vec<(u32, u32)> = observed
        .trace
        .iter()
        .filter(|event| event.code == REMOVED)
        .map(|event| (event.a, event.b))
        .collect();
    assert_eq!(
        removed,
        vec![(1, 1), (2, 0), (3, 1), (4, 0), (2, 0), (4, 0)]
    );
}

#[test]
fn removed_after_snapshot_matches_original_c() {
    let mut script = Script::base(&[1, 2, 3]);
    script.removed_tick = 1u32 << 2;
    let observed = compare(&script);
    assert_eq!(observed.snapshot, vec![1, 2, 3]);
    assert_eq!(observed.refs, vec![0; 16]);
    let ticks: Vec<u32> = observed
        .trace
        .iter()
        .filter(|event| event.code == VIDEO_TICK)
        .map(|event| event.a)
        .collect();
    assert_eq!(ticks, vec![1, 3]);
    let releases: Vec<u32> = observed
        .trace
        .iter()
        .filter(|event| event.code == RELEASE)
        .map(|event| event.a)
        .collect();
    assert_eq!(releases, vec![1, 2, 3]);
    assert_eq!(
        observed
            .trace
            .iter()
            .filter(|event| event.code == PROFILER_START)
            .count(),
        2
    );
}

#[test]
fn source_removed_by_earlier_tick_matches_original_c() {
    let mut script = Script::base(&[1, 2, 3, 4]);
    script.profiler = true;
    script.remove_on_tick = Some(1);
    script.remove_target = 3;
    let observed = compare(&script);
    assert_eq!(observed.snapshot, vec![1, 2, 3, 4]);
    assert_eq!(observed.refs, vec![0; 16]);
    assert_eq!(observed.removed_tick, 1u32 << 3);
    let ticks: Vec<u32> = observed
        .trace
        .iter()
        .filter(|event| event.code == VIDEO_TICK)
        .map(|event| event.a)
        .collect();
    assert_eq!(ticks, vec![1, 2, 4]);
    let releases: Vec<u32> = observed
        .trace
        .iter()
        .filter(|event| event.code == RELEASE)
        .map(|event| event.a)
        .collect();
    assert_eq!(releases, vec![1, 2, 3, 4]);
}

#[test]
fn null_get_ref_matches_original_c() {
    let mut script = Script::base(&[1, 2, 3]);
    script.get_ref_null = 1u32 << 2;
    let observed = compare(&script);
    assert_eq!(observed.snapshot, vec![1, 3]);
    assert_eq!(observed.refs, vec![0; 16]);
    let get_refs: Vec<(u32, u32)> = observed
        .trace
        .iter()
        .filter(|event| event.code == GET_REF)
        .map(|event| (event.a, event.b))
        .collect();
    assert_eq!(get_refs, vec![(1, 1), (2, 0), (3, 1)]);
    assert!(
        !observed
            .trace
            .iter()
            .any(|event| event.code == RELEASE && event.a == 2)
    );
}

#[test]
fn shrink_during_tick_matches_original_c() {
    let mut script = Script::base(&[1, 2, 3, 4]);
    script.profiler = true;
    script.shrink_on_tick = Some(1);
    script.shrink_to = 2;
    let observed = compare(&script);
    assert_eq!(observed.snapshot, vec![1, 2]);
    assert_eq!(observed.refs[1], 0);
    assert_eq!(observed.refs[2], 0);
    assert_eq!(observed.refs[3], 1);
    assert_eq!(observed.refs[4], 1);
    let ticks: Vec<u32> = observed
        .trace
        .iter()
        .filter(|event| event.code == VIDEO_TICK)
        .map(|event| event.a)
        .collect();
    assert_eq!(ticks, vec![1, 2]);
    let releases: Vec<u32> = observed
        .trace
        .iter()
        .filter(|event| event.code == RELEASE)
        .map(|event| event.a)
        .collect();
    assert_eq!(releases, vec![1, 2]);
}

#[test]
fn seconds_bits_and_cur_time_match_original_c() {
    for bits in [0x8000_0000u32, 0x7fc1_2345, 0x3fc0_0000] {
        let mut script = Script::base(&[1]);
        script.profiler = true;
        script.seconds_bits = bits;
        script.cur_time = u64::MAX;
        script.last_time = 0xfeed_face_cafe_beef;
        script.interval_ns = 77;
        let observed = compare(&script);
        assert_eq!(observed.result, u64::MAX);
        assert!(
            observed
                .trace
                .iter()
                .any(|event| event.code == CALLBACKS && event.a == bits)
        );
        assert!(
            observed
                .trace
                .iter()
                .any(|event| event.code == VIDEO_TICK && event.b == bits)
        );
        assert_eq!(
            observed.trace[0],
            Event {
                code: TIMING,
                a: 0,
                b: 0,
                x: u64::MAX,
                y: 0xfeed_face_cafe_beef,
                z: 77,
            }
        );
    }
}

fn dedup(ids: Vec<u32>) -> Vec<u32> {
    let mut out = Vec::new();
    for id in ids {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn random_scripts_match_original_c(
        chain in prop::collection::vec(0u32..16, 0..8).prop_map(dedup),
        stale in prop::collection::vec(0u32..16, 0..4),
        cur_time in any::<u64>(),
        last_time in any::<u64>(),
        interval_ns in any::<u64>(),
        seconds_bits in any::<u32>(),
        removed_snapshot in 0u32..=0xffff,
        removed_tick in 0u32..=0xffff,
        get_ref_null in 0u32..=0xffff,
        remove_on_tick in prop::option::of(0u32..16),
        remove_target in 0u32..16,
        shrink_on_tick in prop::option::of(0u32..16),
        shrink_to in 0u32..8,
        profiler in any::<bool>(),
    ) {
        let script = Script {
            chain,
            stale,
            cur_time,
            last_time,
            interval_ns,
            seconds_bits,
            removed_snapshot,
            removed_tick,
            get_ref_null,
            remove_on_tick,
            remove_target,
            shrink_on_tick,
            shrink_to,
            profiler,
        };
        let live = |id: u32| {
            (script.removed_snapshot & (1u32 << id)) == 0
                && (script.get_ref_null & (1u32 << id)) == 0
        };
        if let Some(id) = script.shrink_on_tick
            && script.chain.contains(&id)
            && live(id)
        {
            prop_assume!(
                script.shrink_to as usize
                    <= script.chain.iter().filter(|&&id| live(id)).count()
            );
        }
        compare(&script);
    }
}
