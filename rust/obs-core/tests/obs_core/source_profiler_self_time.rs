//! Tier 1: self time in the source profiler (#5890, step 1a of #4513).
//!
//! The render hooks wrap a source's whole render, so a scene's or a
//! filter's render time contains the sources rendered inside it. Self time
//! is that time minus the inclusive time of the sources rendered in between,
//! per pass, with the same average, maximum and per-frame sum as the
//! inclusive render time. The clock is scripted: every `now_ns` read is
//! listed in call order.

use std::cell::RefCell;
use std::collections::VecDeque;

use obs_core::source_profiler::{Handle, Host, RangeData, SelfTime, SourceProfiler};

const SCENE: Handle = 0x1000;
const INNER: Handle = 0x2000;
const A: Handle = 0x3000;
const B: Handle = 0x4000;
const FILTER: Handle = 0x5000;

/// A clock from a queue; no GPU, no async sources.
struct Clock(RefCell<VecDeque<u64>>);

impl Clock {
    fn new() -> Self {
        Self(RefCell::new(VecDeque::new()))
    }
    fn at(&self, times: &[u64]) {
        self.0.borrow_mut().extend(times.iter().copied());
    }
}

impl Host for Clock {
    fn now_ns(&self) -> u64 {
        self.0
            .borrow_mut()
            .pop_front()
            .expect("the test scripted every clock read")
    }
    fn enter_graphics(&self) {}
    fn leave_graphics(&self) {}
    fn timer_create(&self) -> Handle {
        0
    }
    fn timer_begin(&self, _: Handle) {}
    fn timer_end(&self, _: Handle) {}
    fn timer_get_data(&self, _: Handle) -> Option<u64> {
        None
    }
    fn timer_destroy(&self, _: Handle) {}
    fn range_create(&self) -> Handle {
        0
    }
    fn range_begin(&self, _: Handle) {}
    fn range_end(&self, _: Handle) {}
    fn range_get_data(&self, _: Handle) -> RangeData {
        RangeData::default()
    }
    fn range_destroy(&self, _: Handle) {}
    fn is_async_video(&self, _: Handle) -> bool {
        false
    }
    fn last_async_ts(&self, _: Handle) -> u64 {
        0
    }
    fn warn_disjoint(&self) {}
    fn collect_scope_begin(&self) {}
    fn collect_scope_end(&self) {}
}

/// A render pass of `source` and the passes nested in it, at scripted
/// times: `Pass(source, start, end, children)`.
struct Pass(Handle, u64, u64, Vec<Pass>);

fn script(pass: &Pass, out: &mut Vec<u64>) {
    out.push(pass.1);
    for child in &pass.3 {
        script(child, out);
    }
    out.push(pass.2);
}

fn render(p: &SourceProfiler, host: &Clock, pass: &Pass) {
    let (start, timer) = p.source_render_begin(host).expect("profiler enabled");
    for child in &pass.3 {
        render(p, host, child);
    }
    p.source_render_end(pass.0, start, timer, host);
}

/// One frame: every source in `sources` ticks (1 ns), then `passes` render.
fn frame(p: &SourceProfiler, host: &Clock, sources: &[Handle], passes: &[Pass]) {
    p.frame_begin();
    for &source in sources {
        host.at(&[0, 1]);
        let start = p.source_tick_start(host);
        p.source_tick_end(source, start, host);
    }
    let mut times = Vec::new();
    for pass in passes {
        script(pass, &mut times);
    }
    host.at(&times);
    for pass in passes {
        render(p, host, pass);
    }
    p.frame_collect(host);
}

fn profiler(host: &Clock) -> SourceProfiler {
    let p = SourceProfiler::new();
    p.reset_video(30, 1, host);
    p.enable(true);
    p
}

/// Frame `n` is collected at the end of frame `n + 1`: an empty frame
/// collects the last one.
fn settle(p: &SourceProfiler, host: &Clock, sources: &[Handle]) {
    frame(p, host, sources, &[]);
}

fn self_time(p: &SourceProfiler, source: Handle) -> SelfTime {
    p.fill_self_time(source)
        .unwrap_or_else(|| panic!("no self time for {source:#x}"))
}

fn leaf(source: Handle, start: u64, end: u64) -> Pass {
    Pass(source, start, end, Vec::new())
}

#[test]
fn scene_self_time_excludes_its_items() {
    let host = Clock::new();
    let p = profiler(&host);
    let sources = [SCENE, A, B];
    // scene 1000..1070 (70): A 1010..1030 (20), B 1030..1060 (30)
    let scene = Pass(
        SCENE,
        1000,
        1070,
        vec![leaf(A, 1010, 1030), leaf(B, 1030, 1060)],
    );
    frame(&p, &host, &sources, &[scene]);
    settle(&p, &host, &sources);

    assert_eq!(
        self_time(&p, SCENE),
        SelfTime {
            avg: 20,
            max: 20,
            sum: 20
        }
    );
    assert_eq!(self_time(&p, A).avg, 20);
    assert_eq!(self_time(&p, B).avg, 30);
    // The inclusive time is unchanged.
    let Some(inclusive) = (match p.fill_result(SCENE, &host) {
        obs_core::source_profiler::Fill::Found(r) => Some(r),
        _ => None,
    }) else {
        panic!("no inclusive result");
    };
    assert_eq!(inclusive.render_avg, 70);
}

#[test]
fn filter_self_time_excludes_the_source_below() {
    let host = Clock::new();
    let p = profiler(&host);
    let sources = [FILTER, A];
    // filter 0..50: the source below 5..45 (40)
    frame(
        &p,
        &host,
        &sources,
        &[Pass(FILTER, 0, 50, vec![leaf(A, 5, 45)])],
    );
    settle(&p, &host, &sources);
    assert_eq!(self_time(&p, FILTER).avg, 10);
    assert_eq!(self_time(&p, A).avg, 40);
}

#[test]
fn nested_scene_subtracts_only_its_direct_children() {
    let host = Clock::new();
    let p = profiler(&host);
    let sources = [SCENE, INNER, A];
    // scene 0..100 > inner 10..90 > A 20..60
    let tree = Pass(
        SCENE,
        0,
        100,
        vec![Pass(INNER, 10, 90, vec![leaf(A, 20, 60)])],
    );
    frame(&p, &host, &sources, &[tree]);
    settle(&p, &host, &sources);
    assert_eq!(self_time(&p, SCENE).avg, 20); // 100 - 80
    assert_eq!(self_time(&p, INNER).avg, 40); // 80 - 40
    assert_eq!(self_time(&p, A).avg, 40);
}

#[test]
fn source_rendered_twice_sums_both_passes() {
    let host = Clock::new();
    let p = profiler(&host);
    let sources = [SCENE, A];
    // A on its own (10), then inside the scene (15); the scene 100..130
    frame(
        &p,
        &host,
        &sources,
        &[
            leaf(A, 0, 10),
            Pass(SCENE, 100, 130, vec![leaf(A, 105, 120)]),
        ],
    );
    settle(&p, &host, &sources);
    // first pass 10, both passes 25, as render_avg and render_sum count them
    assert_eq!(
        self_time(&p, A),
        SelfTime {
            avg: 10,
            max: 10,
            sum: 25
        }
    );
    assert_eq!(self_time(&p, SCENE).avg, 15);
}

#[test]
fn averages_and_maxima_over_frames() {
    let host = Clock::new();
    let p = profiler(&host);
    let sources = [SCENE, A];
    // scene self 10 then 30
    frame(
        &p,
        &host,
        &sources,
        &[Pass(SCENE, 0, 50, vec![leaf(A, 0, 40)])],
    );
    frame(
        &p,
        &host,
        &sources,
        &[Pass(SCENE, 0, 70, vec![leaf(A, 0, 40)])],
    );
    settle(&p, &host, &sources);
    assert_eq!(
        self_time(&p, SCENE),
        SelfTime {
            avg: 20,
            max: 30,
            sum: 20
        }
    );
}

#[test]
fn a_child_longer_than_its_parent_gives_zero() {
    // Clocks are monotonic, so this needs a parent that ends before its
    // child: self time never wraps below zero.
    let host = Clock::new();
    let p = profiler(&host);
    let sources = [SCENE, A];
    frame(
        &p,
        &host,
        &sources,
        &[Pass(SCENE, 0, 10, vec![leaf(A, 0, 20)])],
    );
    settle(&p, &host, &sources);
    assert_eq!(self_time(&p, SCENE).avg, 0);
}

#[test]
fn no_self_time_while_disabled_or_unknown() {
    let host = Clock::new();
    let p = SourceProfiler::new();
    p.reset_video(30, 1, &host);
    assert_eq!(p.fill_self_time(A), None);
    p.enable(true);
    frame(&p, &host, &[A], &[leaf(A, 0, 5)]);
    settle(&p, &host, &[A]);
    assert_eq!(p.fill_self_time(B), None);
    assert!(p.fill_self_time(A).is_some());
}
