//! Tier 1: `obs_source::video_render` over a recording model of a few
//! sources: the validity check, the reference, each field read, the skip,
//! the updates, the draws and the debug marker, one access at a time,
//! mirroring the cases of `test_source_video_render`: the NULL line, a
//! source being destroyed, no video, disabled or without data (a filter
//! skips itself), the async update with and without deinterlacing and
//! while its filters draw, and each draw (the filter chain, the main
//! render, the filter target, the deinterlacer, the async frame). With
//! `recurse` on, the model's filter chain and filter target draw through
//! the core again, as libobs does. The model fails a test on a release
//! without its reference.
use obs_source::render_route::{
    Draw, FLAG_ASYNC, FLAG_AUDIO, FLAG_VIDEO, TYPE_FILTER, TYPE_INPUT, TYPE_SCENE, TYPE_TRANSITION,
};
use obs_source::video_render::{
    DEBUG_MARKERS, Host, draw_route, render_video, type_format, video_render,
};
use std::cell::RefCell;
use std::ffi::CStr;

const NODES: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Valid(Option<usize>),
    GetRef(usize),
    Release(usize),
    Type(usize),
    Flags(usize),
    FilterParent(usize),
    Skip(usize),
    RenderingFilter(usize),
    Deinterlacing(usize),
    DeinterlaceUpdate(usize),
    UpdateAsync(usize),
    HasData(usize),
    Enabled(usize),
    HasFilters(usize),
    HasVideoRender(usize),
    FilterTarget(usize),
    FilterTargetRef(usize),
    RenderFilters(usize),
    MainRender(usize),
    DeinterlaceRender(usize),
    AsyncRender(usize),
    MarkerBegin(&'static str, usize),
    MarkerEnd,
}

#[derive(Debug, Clone, Copy)]
struct Node {
    /// `obs_source_get_ref()` gives nothing (the source is being destroyed).
    dying: bool,
    source_type: i32,
    flags: u32,
    filter_parent: bool,
    rendering_filter: bool,
    deinterlacing: bool,
    has_data: bool,
    enabled: bool,
    /// The first filter, `None` without filters.
    first_filter: Option<usize>,
    video_render: bool,
    filter_target: Option<usize>,
}

impl Node {
    /// A plain video input with data, enabled, with a video_render.
    const fn plain() -> Self {
        Node {
            dying: false,
            source_type: TYPE_INPUT,
            flags: FLAG_VIDEO,
            filter_parent: false,
            rendering_filter: false,
            deinterlacing: false,
            has_data: true,
            enabled: true,
            first_filter: None,
            video_render: true,
            filter_target: None,
        }
    }
}

struct State {
    nodes: [Node; NODES],
    refs: [i32; NODES],
    valid: bool,
    markers: bool,
    recurse: bool,
    events: Vec<Event>,
}

struct Model {
    s: RefCell<State>,
}

impl Model {
    fn new() -> Self {
        Model {
            s: RefCell::new(State {
                nodes: [Node::plain(); NODES],
                refs: [0; NODES],
                valid: true,
                markers: false,
                recurse: false,
                events: Vec::new(),
            }),
        }
    }
    fn with(self, f: impl FnOnce(&mut State)) -> Self {
        f(&mut self.s.borrow_mut());
        self
    }
    fn node(&self, n: usize) -> Node {
        self.s.borrow().nodes[n]
    }
    fn push(&self, event: Event) {
        self.s.borrow_mut().events.push(event);
    }
    fn events(&self) -> Vec<Event> {
        std::mem::take(&mut self.s.borrow_mut().events)
    }
    /// Every reference given back.
    #[track_caller]
    fn balanced(&self) {
        assert_eq!(self.s.borrow().refs, [0; NODES], "references");
    }
}

impl Host for Model {
    type Source = usize;
    fn valid(&self, source: Option<usize>) -> bool {
        self.push(Event::Valid(source));
        source.is_some() && self.s.borrow().valid
    }
    fn get_ref(&self, n: usize) -> Option<usize> {
        self.push(Event::GetRef(n));
        if self.node(n).dying {
            return None;
        }
        self.s.borrow_mut().refs[n] += 1;
        Some(n)
    }
    fn release(&self, n: usize) {
        self.push(Event::Release(n));
        let mut s = self.s.borrow_mut();
        assert!(s.refs[n] > 0, "release without a reference");
        s.refs[n] -= 1;
    }
    fn source_type(&self, n: usize) -> i32 {
        self.push(Event::Type(n));
        self.node(n).source_type
    }
    fn output_flags(&self, n: usize) -> u32 {
        self.push(Event::Flags(n));
        self.node(n).flags
    }
    fn has_filter_parent(&self, n: usize) -> bool {
        self.push(Event::FilterParent(n));
        self.node(n).filter_parent
    }
    fn skip_video_filter(&self, n: usize) {
        self.push(Event::Skip(n));
    }
    fn rendering_filter(&self, n: usize) -> bool {
        self.push(Event::RenderingFilter(n));
        self.node(n).rendering_filter
    }
    fn deinterlacing(&self, n: usize) -> bool {
        self.push(Event::Deinterlacing(n));
        self.node(n).deinterlacing
    }
    fn deinterlace_update_async_video(&self, n: usize) {
        self.push(Event::DeinterlaceUpdate(n));
    }
    fn update_async_video(&self, n: usize) {
        self.push(Event::UpdateAsync(n));
    }
    fn has_data(&self, n: usize) -> bool {
        self.push(Event::HasData(n));
        self.node(n).has_data
    }
    fn enabled(&self, n: usize) -> bool {
        self.push(Event::Enabled(n));
        self.node(n).enabled
    }
    fn has_filters(&self, n: usize) -> bool {
        self.push(Event::HasFilters(n));
        self.node(n).first_filter.is_some()
    }
    fn has_video_render(&self, n: usize) -> bool {
        self.push(Event::HasVideoRender(n));
        self.node(n).video_render
    }
    fn filter_target(&self, n: usize) -> Option<usize> {
        self.push(Event::FilterTarget(n));
        self.node(n).filter_target
    }
    fn filter_target_ref(&self, n: usize) -> Option<usize> {
        self.push(Event::FilterTargetRef(n));
        let target = self.node(n).filter_target?;
        self.s.borrow_mut().refs[target] += 1;
        Some(target)
    }
    fn render_filters(&self, n: usize) {
        self.push(Event::RenderFilters(n));
        if self.s.borrow().recurse {
            // obs_source_render_filters(): the first filter drawn with
            // rendering_filter set, cleared after.
            let first = self.node(n).first_filter;
            self.s.borrow_mut().nodes[n].rendering_filter = true;
            video_render(self, first);
            self.s.borrow_mut().nodes[n].rendering_filter = false;
        }
    }
    fn main_render(&self, n: usize) {
        self.push(Event::MainRender(n));
    }
    fn deinterlace_render(&self, n: usize) {
        self.push(Event::DeinterlaceRender(n));
    }
    fn render_async_video(&self, n: usize) {
        self.push(Event::AsyncRender(n));
    }
    fn debug_markers(&self) -> bool {
        self.s.borrow().markers
    }
    fn marker_begin(&self, format: &'static CStr, n: usize) {
        self.push(Event::MarkerBegin(format.to_str().unwrap(), n));
    }
    fn marker_end(&self) {
        self.push(Event::MarkerEnd);
    }
}

use Event::*;

/// The reads of an active plain input up to the draw route: the type and
/// flags twice, the data and `enabled`.
fn active_input(n: usize) -> Vec<Event> {
    vec![Type(n), Flags(n), Type(n), Flags(n), HasData(n), Enabled(n)]
}

/// `active_input()` inside the validity check and the reference, with
/// `draw` in between.
fn bracketed(n: usize, inner: &[Event]) -> Vec<Event> {
    let mut events = vec![Valid(Some(n)), GetRef(n)];
    events.extend_from_slice(inner);
    events.push(Release(n));
    events
}

fn seq(parts: &[&[Event]]) -> Vec<Event> {
    parts.iter().flat_map(|p| p.iter().copied()).collect()
}

// --- obs_source_video_render() ---------------------------------------------

#[test]
fn null_source_is_only_checked() {
    let m = Model::new();
    video_render(&m, None);
    assert_eq!(m.events(), vec![Valid(None)]);
    m.balanced();
}

#[test]
fn a_source_being_destroyed_is_not_drawn() {
    let m = Model::new().with(|s| s.nodes[0].dying = true);
    video_render(&m, Some(0));
    assert_eq!(m.events(), vec![Valid(Some(0)), GetRef(0)]);
    m.balanced();
}

#[test]
fn a_plain_input_draws_its_main_render_inside_its_reference() {
    let m = Model::new();
    video_render(&m, Some(0));
    assert_eq!(
        m.events(),
        bracketed(
            0,
            &seq(&[
                &active_input(0),
                &[HasFilters(0), HasVideoRender(0), MainRender(0)]
            ])
        )
    );
    m.balanced();
}

// --- source_render_video(): no video --------------------------------------

#[test]
fn an_input_without_video_draws_nothing() {
    for flags in [0, FLAG_AUDIO, FLAG_ASYNC, FLAG_AUDIO | FLAG_ASYNC] {
        for parent in [false, true] {
            let m = Model::new().with(|s| {
                s.nodes[0].flags = flags;
                s.nodes[0].filter_parent = parent;
            });
            render_video(&m, 0);
            let mut want = vec![Type(0), Flags(0), FilterParent(0)];
            if parent {
                want.push(Skip(0));
            }
            assert_eq!(m.events(), want, "{flags:#x} {parent}");
        }
    }
}

#[test]
fn a_filter_never_reads_its_flags() {
    // A filter is never "no video", and the async check is for inputs.
    for flags in [0, FLAG_VIDEO, FLAG_ASYNC, u32::MAX] {
        let m = Model::new().with(|s| {
            s.nodes[0].source_type = TYPE_FILTER;
            s.nodes[0].flags = flags;
            s.nodes[0].filter_parent = true;
        });
        render_video(&m, 0);
        assert_eq!(
            m.events(),
            vec![
                Type(0),
                Type(0),
                HasData(0),
                Enabled(0),
                HasFilters(0),
                HasVideoRender(0),
                MainRender(0)
            ],
            "{flags:#x}"
        );
    }
}

#[test]
fn scenes_and_transitions_read_their_flags_once() {
    for source_type in [TYPE_SCENE, TYPE_TRANSITION, 7] {
        let m = Model::new().with(|s| s.nodes[0].source_type = source_type);
        render_video(&m, 0);
        assert_eq!(
            m.events(),
            vec![
                Type(0),
                Flags(0),
                Type(0),
                HasData(0),
                Enabled(0),
                HasFilters(0),
                HasVideoRender(0),
                MainRender(0)
            ],
            "{source_type}"
        );
    }
}

// --- source_render_video(): the async update -------------------------------

#[test]
fn an_async_input_updates_its_frame_first() {
    let m = Model::new().with(|s| {
        s.nodes[0].flags = FLAG_VIDEO | FLAG_ASYNC;
        s.nodes[0].video_render = false;
    });
    render_video(&m, 0);
    assert_eq!(
        m.events(),
        vec![
            Type(0),
            Flags(0),
            Type(0),
            Flags(0),
            RenderingFilter(0),
            Deinterlacing(0),
            UpdateAsync(0),
            HasData(0),
            Enabled(0),
            HasFilters(0),
            HasVideoRender(0),
            FilterTarget(0),
            Deinterlacing(0),
            AsyncRender(0)
        ]
    );
}

#[test]
fn a_deinterlaced_async_input_updates_the_deinterlacer_too() {
    let m = Model::new().with(|s| {
        s.nodes[0].flags = FLAG_VIDEO | FLAG_ASYNC;
        s.nodes[0].video_render = false;
        s.nodes[0].deinterlacing = true;
    });
    render_video(&m, 0);
    assert_eq!(
        m.events(),
        vec![
            Type(0),
            Flags(0),
            Type(0),
            Flags(0),
            RenderingFilter(0),
            Deinterlacing(0),
            DeinterlaceUpdate(0),
            UpdateAsync(0),
            HasData(0),
            Enabled(0),
            HasFilters(0),
            HasVideoRender(0),
            FilterTarget(0),
            Deinterlacing(0),
            DeinterlaceRender(0)
        ]
    );
}

#[test]
fn an_async_input_drawn_by_its_filters_is_not_updated() {
    let m = Model::new().with(|s| {
        s.nodes[0].flags = FLAG_VIDEO | FLAG_ASYNC;
        s.nodes[0].rendering_filter = true;
        s.nodes[0].first_filter = Some(1);
    });
    render_video(&m, 0);
    assert_eq!(
        m.events(),
        vec![
            Type(0),
            Flags(0),
            Type(0),
            Flags(0),
            RenderingFilter(0),
            HasData(0),
            Enabled(0),
            HasFilters(0),
            RenderingFilter(0),
            HasVideoRender(0),
            MainRender(0)
        ]
    );
}

// --- source_render_video(): inactive ---------------------------------------

#[test]
fn without_data_enabled_is_not_read() {
    for parent in [false, true] {
        let m = Model::new().with(|s| {
            s.nodes[0].has_data = false;
            s.nodes[0].filter_parent = parent;
        });
        render_video(&m, 0);
        let mut want = seq(&[&active_input(0)[..5], &[FilterParent(0)]]);
        if parent {
            want.push(Skip(0));
        }
        assert_eq!(m.events(), want, "{parent}");
    }
}

#[test]
fn a_disabled_source_draws_nothing_and_a_disabled_filter_skips() {
    for parent in [false, true] {
        let m = Model::new().with(|s| {
            s.nodes[0].enabled = false;
            s.nodes[0].filter_parent = parent;
        });
        render_video(&m, 0);
        let mut want = seq(&[&active_input(0), &[FilterParent(0)]]);
        if parent {
            want.push(Skip(0));
        }
        assert_eq!(m.events(), want, "{parent}");
    }
}

// --- source_draw_route() and the draw --------------------------------------

/// (filters, rendering_filter, video_render, filter target, deinterlacing),
/// the reads and the draw.
type RouteCase = (bool, bool, bool, bool, bool, &'static [Event], Draw);

/// How to set node 0 up, and the events after `active_input()`.
type DrawCase = (fn(&mut Node), &'static [Event]);

#[test]
fn the_route_reads_each_value_only_when_asked() {
    // (filters, rendering_filter, video_render, filter target,
    // deinterlacing) -> the reads and the draw
    let cases: [RouteCase; 7] = [
        (
            true,
            false,
            true,
            true,
            true,
            &[HasFilters(0), RenderingFilter(0)],
            Draw::Filters,
        ),
        (
            true,
            true,
            true,
            true,
            true,
            &[HasFilters(0), RenderingFilter(0), HasVideoRender(0)],
            Draw::Main,
        ),
        (
            false,
            true,
            true,
            true,
            true,
            &[HasFilters(0), HasVideoRender(0)],
            Draw::Main,
        ),
        (
            false,
            false,
            false,
            true,
            true,
            &[HasFilters(0), HasVideoRender(0), FilterTarget(0)],
            Draw::Target,
        ),
        (
            true,
            true,
            false,
            true,
            false,
            &[
                HasFilters(0),
                RenderingFilter(0),
                HasVideoRender(0),
                FilterTarget(0),
            ],
            Draw::Target,
        ),
        (
            false,
            false,
            false,
            false,
            true,
            &[
                HasFilters(0),
                HasVideoRender(0),
                FilterTarget(0),
                Deinterlacing(0),
            ],
            Draw::Deinterlace,
        ),
        (
            false,
            false,
            false,
            false,
            false,
            &[
                HasFilters(0),
                HasVideoRender(0),
                FilterTarget(0),
                Deinterlacing(0),
            ],
            Draw::Async,
        ),
    ];
    for (filters, rendering_filter, render, target, deinterlacing, reads, draw) in cases {
        let m = Model::new().with(|s| {
            let n = &mut s.nodes[0];
            n.first_filter = filters.then_some(1);
            n.rendering_filter = rendering_filter;
            n.video_render = render;
            n.filter_target = target.then_some(2);
            n.deinterlacing = deinterlacing;
        });
        assert_eq!(draw_route(&m, 0), draw);
        assert_eq!(m.events(), reads.to_vec(), "{draw:?}");
    }
}

#[test]
fn each_route_makes_its_one_draw() {
    let draws: [DrawCase; 5] = [
        (
            |n| n.first_filter = Some(1),
            &[HasFilters(0), RenderingFilter(0), RenderFilters(0)],
        ),
        (|_| {}, &[HasFilters(0), HasVideoRender(0), MainRender(0)]),
        (
            |n| {
                n.video_render = false;
                n.filter_target = Some(2);
            },
            // the target read for the route and again for the draw
            &[
                HasFilters(0),
                HasVideoRender(0),
                FilterTarget(0),
                FilterTargetRef(0),
                // node 2's own draw, on that reference
                Type(2),
                Flags(2),
                Type(2),
                Flags(2),
                HasData(2),
                Enabled(2),
                HasFilters(2),
                HasVideoRender(2),
                MainRender(2),
                Release(2),
            ],
        ),
        (
            |n| {
                n.video_render = false;
                n.deinterlacing = true;
            },
            &[
                HasFilters(0),
                HasVideoRender(0),
                FilterTarget(0),
                Deinterlacing(0),
                DeinterlaceRender(0),
            ],
        ),
        (
            |n| n.video_render = false,
            &[
                HasFilters(0),
                HasVideoRender(0),
                FilterTarget(0),
                Deinterlacing(0),
                AsyncRender(0),
            ],
        ),
    ];
    for (set, tail) in draws {
        let m = Model::new().with(|s| set(&mut s.nodes[0]));
        render_video(&m, 0);
        assert_eq!(m.events(), seq(&[&active_input(0), tail]));
    }
}

// --- the debug marker -------------------------------------------------------

#[test]
fn the_marker_is_off_as_in_the_c() {
    const { assert!(!DEBUG_MARKERS) };
}

#[test]
fn the_type_formats_are_the_c_strings() {
    for (source_type, format) in [
        (TYPE_INPUT, c"Input: %s"),
        (TYPE_FILTER, c"Filter: %s"),
        (TYPE_TRANSITION, c"Transition: %s"),
        (TYPE_SCENE, c"Scene: %s"),
        (4, c"[Unknown]: %s"),
        (-1, c"[Unknown]: %s"),
        (i32::MAX, c"[Unknown]: %s"),
    ] {
        assert_eq!(type_format(source_type), format, "{source_type}");
    }
}

#[test]
fn with_markers_on_the_draw_is_bracketed() {
    let m = Model::new().with(|s| s.markers = true);
    render_video(&m, 0);
    assert_eq!(
        m.events(),
        seq(&[
            &active_input(0),
            &[
                Type(0),
                MarkerBegin("Input: %s", 0),
                HasFilters(0),
                HasVideoRender(0),
                MainRender(0),
                MarkerEnd
            ],
        ])
    );
    // Nothing drawn, no marker.
    let m = Model::new().with(|s| {
        s.markers = true;
        s.nodes[0].enabled = false;
    });
    render_video(&m, 0);
    assert!(!m.events().contains(&MarkerEnd));
}

// --- the recursion ----------------------------------------------------------

#[test]
fn the_filter_chain_draws_through_the_core_again() {
    // Input 0 with filter 1 (no video_render) whose target is 0.
    let m = Model::new().with(|s| {
        s.recurse = true;
        s.nodes[0].first_filter = Some(1);
        s.nodes[1].source_type = TYPE_FILTER;
        s.nodes[1].filter_parent = true;
        s.nodes[1].video_render = false;
        s.nodes[1].filter_target = Some(0);
    });
    video_render(&m, Some(0));
    let filter = bracketed(
        1,
        &[
            Type(1),
            Type(1),
            HasData(1),
            Enabled(1),
            HasFilters(1),
            HasVideoRender(1),
            FilterTarget(1),
            FilterTargetRef(1),
        ],
    );
    // the input again, now with rendering_filter set: its main render, on the
    // reference the filter took
    let target = seq(&[
        &active_input(0),
        &[
            HasFilters(0),
            RenderingFilter(0),
            HasVideoRender(0),
            MainRender(0),
        ],
    ]);
    let mut want = vec![Valid(Some(0)), GetRef(0)];
    want.extend(active_input(0));
    want.extend([HasFilters(0), RenderingFilter(0), RenderFilters(0)]);
    want.extend(filter.iter().copied().take(filter.len() - 1));
    want.extend(target);
    want.extend([Release(0), Release(1), Release(0)]);
    assert_eq!(m.events(), want);
    m.balanced();
    assert!(!m.node(0).rendering_filter);
}

#[test]
fn every_input_draws_at_most_once_and_gives_its_reference_back() {
    let draws = |e: &Event| {
        matches!(
            e,
            RenderFilters(_) | MainRender(_) | DeinterlaceRender(_) | AsyncRender(_) | Skip(_)
        )
    };
    for source_type in [TYPE_INPUT, TYPE_FILTER, TYPE_TRANSITION, TYPE_SCENE] {
        for bits in 0..1024_u32 {
            let bit = |i: u32| bits & (1 << i) != 0;
            let m = Model::new().with(|s| {
                let n = &mut s.nodes[0];
                n.source_type = source_type;
                n.flags =
                    (if bit(0) { FLAG_VIDEO } else { 0 }) | if bit(1) { FLAG_ASYNC } else { 0 };
                n.filter_parent = bit(2);
                n.rendering_filter = bit(3);
                n.deinterlacing = bit(4);
                n.has_data = bit(5);
                n.enabled = bit(6);
                n.first_filter = bit(7).then_some(1);
                n.video_render = bit(8);
                n.filter_target = bit(9).then_some(2);
            });
            video_render(&m, Some(0));
            let events = m.events();
            assert!(
                events.iter().filter(|e| draws(e)).count() <= 1,
                "{events:?}"
            );
            assert_eq!(events.last(), Some(&Release(0)));
            m.balanced();
        }
    }
}
