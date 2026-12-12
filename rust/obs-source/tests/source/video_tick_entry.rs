//! Tier 1: `obs_source::video_tick_entry` over a recording model of a source
//! and its filters: the validity check, `info.type`, `info.output_flags`,
//! the three counts (`defer_update_count`, `show_refs`, `activate_refs`),
//! `filter_texrender`, `showing`, `active`, `filters`, `context.data`,
//! `info.video_tick`, `async_rendered` and `deinterlace_rendered`, and the
//! calls (`obs_transition_tick()`, `async_tick()`, `process_media_actions()`,
//! `obs_source_deferred_update()`, `gs_texrender_reset()`, the show, hide,
//! activate and deactivate steps and the plugin's `video_tick`), one access
//! at a time. Hooks change the model from inside a call, as a plugin or a
//! step can, so a value read once too often, too early or too late shows:
//! the output flags read again after `async_tick()`, the activate count
//! loaded only after the show edge, the filter count read after the
//! source's own step, and the two rendered flags cleared after the plugin's
//! callback.
use obs_source::video_tick_entry::{Host, Pass, edge_pass, video_tick};
use std::cell::RefCell;
use std::collections::BTreeMap;

const TYPE_INPUT: i32 = 0;
const TYPE_FILTER: i32 = 1;
const TYPE_TRANSITION: i32 = 2;
const VIDEO: u32 = 1;
const ASYNC: u32 = 1 << 2;
const CONTROLLABLE_MEDIA: u32 = 1 << 13;
const SECONDS: f32 = 0.016_666_668;

/// The source is token 0; its filters are 1, 2, ...
const SOURCE: u32 = 0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Event {
    Valid(Option<u32>),
    Type(u32),
    TransitionTick(u32, f32),
    Flags(u32),
    AsyncTick(u32),
    Media(u32),
    DeferCount(u32),
    DeferredUpdate(u32),
    HasTexrender(u32),
    ResetTexrender(u32),
    ShowRefs(u32),
    Showing(u32),
    Show(u32),
    Hide(u32),
    SetShowing(u32, bool),
    ActivateRefs(u32),
    Active(u32),
    Activate(u32),
    Deactivate(u32),
    SetActive(u32, bool),
    LockFilters(u32),
    UnlockFilters(u32),
    FilterCount(u32),
    FilterGetRef(u32, usize),
    ReleaseFilter(u32),
    HasData(u32),
    HasVideoTick(u32),
    VideoTick(u32, f32),
    ClearAsync(u32),
    ClearDeinterlace(u32),
}

#[derive(Debug, Clone, Default)]
struct Fields {
    source_type: i32,
    flags: u32,
    defer: i64,
    texrender: bool,
    show_refs: i64,
    showing: bool,
    activate_refs: i64,
    active: bool,
    filters: Vec<u32>,
    /// The last reference is gone: `obs_source_get_ref()` gives NULL.
    gone: bool,
    /// References the walk holds: taken by `filter_get_ref`, dropped by
    /// `release_filter`.
    refs: i64,
    /// The source's filter lock is held.
    locked: bool,
    data: bool,
    video_tick: bool,
    async_rendered: bool,
    deinterlace_rendered: bool,
}

/// What a hook does to the model when its call is made.
type Hook = Box<dyn Fn(&mut BTreeMap<u32, Fields>)>;

struct Model {
    sources: RefCell<BTreeMap<u32, Fields>>,
    log: RefCell<Vec<Event>>,
    hooks: Vec<(Event, Hook)>,
}

impl Model {
    fn new(source: Fields, filters: usize) -> Self {
        let mut sources = BTreeMap::new();
        let mut source = source;
        source.filters = (1..=u32::try_from(filters).unwrap()).collect();
        for &f in &source.filters {
            sources.insert(
                f,
                Fields {
                    source_type: TYPE_FILTER,
                    flags: VIDEO,
                    ..Fields::default()
                },
            );
        }
        sources.insert(SOURCE, source);
        Self {
            sources: RefCell::new(sources),
            log: RefCell::new(Vec::new()),
            hooks: Vec::new(),
        }
    }

    fn hook(mut self, on: Event, hook: impl Fn(&mut BTreeMap<u32, Fields>) + 'static) -> Self {
        self.hooks.push((on, Box::new(hook)));
        self
    }

    fn record(&self, event: Event) {
        self.log.borrow_mut().push(event);
        for (on, hook) in &self.hooks {
            if *on == event {
                hook(&mut self.sources.borrow_mut());
            }
        }
    }

    fn get<T>(&self, s: u32, read: impl Fn(&Fields) -> T) -> T {
        read(&self.sources.borrow()[&s])
    }

    fn set(&self, s: u32, write: impl Fn(&mut Fields)) {
        write(self.sources.borrow_mut().get_mut(&s).unwrap());
    }

    fn log(&self) -> Vec<Event> {
        self.log.borrow().clone()
    }

    fn fields(&self, s: u32) -> Fields {
        self.sources.borrow()[&s].clone()
    }

    fn tick(&self) {
        video_tick(self, Some(SOURCE), SECONDS);
    }

    /// A filter's step runs with the source's filter lock released and a
    /// reference held on the filter (#6497).
    fn stepped(&self, s: u32) {
        if s != SOURCE {
            assert!(
                !self.get(SOURCE, |f| f.locked),
                "filter {s} stepped under the filter lock"
            );
            assert!(
                self.get(s, |f| f.refs) > 0,
                "filter {s} stepped without a reference"
            );
        }
    }
}

impl Host for Model {
    type Source = u32;

    fn valid(&self, source: Option<u32>) -> bool {
        self.record(Event::Valid(source));
        source.is_some()
    }
    fn source_type(&self, s: u32) -> i32 {
        self.record(Event::Type(s));
        self.get(s, |f| f.source_type)
    }
    fn transition_tick(&self, s: u32, seconds: f32) {
        self.record(Event::TransitionTick(s, seconds));
    }
    fn output_flags(&self, s: u32) -> u32 {
        self.record(Event::Flags(s));
        self.get(s, |f| f.flags)
    }
    fn async_tick(&self, s: u32) {
        self.record(Event::AsyncTick(s));
    }
    fn process_media_actions(&self, s: u32) {
        self.record(Event::Media(s));
    }
    fn defer_update_count(&self, s: u32) -> i64 {
        self.record(Event::DeferCount(s));
        self.get(s, |f| f.defer)
    }
    fn deferred_update(&self, s: u32) {
        self.record(Event::DeferredUpdate(s));
    }
    fn has_filter_texrender(&self, s: u32) -> bool {
        self.record(Event::HasTexrender(s));
        self.get(s, |f| f.texrender)
    }
    fn reset_filter_texrender(&self, s: u32) {
        self.record(Event::ResetTexrender(s));
    }
    fn show_refs(&self, s: u32) -> i64 {
        self.record(Event::ShowRefs(s));
        self.get(s, |f| f.show_refs)
    }
    fn showing(&self, s: u32) -> bool {
        self.record(Event::Showing(s));
        self.get(s, |f| f.showing)
    }
    fn show_source(&self, s: u32) {
        self.stepped(s);
        self.record(Event::Show(s));
    }
    fn hide_source(&self, s: u32) {
        self.stepped(s);
        self.record(Event::Hide(s));
    }
    fn set_showing(&self, s: u32, showing: bool) {
        self.record(Event::SetShowing(s, showing));
        self.set(s, |f| f.showing = showing);
    }
    fn activate_refs(&self, s: u32) -> i64 {
        self.record(Event::ActivateRefs(s));
        self.get(s, |f| f.activate_refs)
    }
    fn active(&self, s: u32) -> bool {
        self.record(Event::Active(s));
        self.get(s, |f| f.active)
    }
    fn activate_source(&self, s: u32) {
        self.stepped(s);
        self.record(Event::Activate(s));
    }
    fn deactivate_source(&self, s: u32) {
        self.stepped(s);
        self.record(Event::Deactivate(s));
    }
    fn set_active(&self, s: u32, active: bool) {
        self.record(Event::SetActive(s, active));
        self.set(s, |f| f.active = active);
    }
    fn lock_filters(&self, s: u32) {
        self.record(Event::LockFilters(s));
        assert!(!self.get(s, |f| f.locked));
        self.set(s, |f| f.locked = true);
    }
    fn unlock_filters(&self, s: u32) {
        self.record(Event::UnlockFilters(s));
        assert!(self.get(s, |f| f.locked));
        self.set(s, |f| f.locked = false);
    }
    fn filter_count(&self, s: u32) -> usize {
        self.record(Event::FilterCount(s));
        assert!(
            self.get(s, |f| f.locked),
            "filters.num read without the lock"
        );
        self.get(s, |f| f.filters.len())
    }
    fn filter_get_ref(&self, s: u32, index: usize) -> Option<u32> {
        self.record(Event::FilterGetRef(s, index));
        assert!(
            self.get(s, |f| f.locked),
            "filters.array read without the lock"
        );
        let filter = self.get(s, |f| f.filters[index]);
        if self.get(filter, |f| f.gone) {
            return None;
        }
        self.set(filter, |f| f.refs += 1);
        Some(filter)
    }
    fn release_filter(&self, filter: u32) {
        self.record(Event::ReleaseFilter(filter));
        assert!(self.get(filter, |f| f.refs) > 0);
        self.set(filter, |f| f.refs -= 1);
    }
    fn has_data(&self, s: u32) -> bool {
        self.record(Event::HasData(s));
        self.get(s, |f| f.data)
    }
    fn has_video_tick(&self, s: u32) -> bool {
        self.record(Event::HasVideoTick(s));
        self.get(s, |f| f.video_tick)
    }
    fn call_video_tick(&self, s: u32, seconds: f32) {
        assert!(self.get(s, |f| f.data && f.video_tick));
        self.record(Event::VideoTick(s, seconds));
    }
    fn clear_async_rendered(&self, s: u32) {
        self.record(Event::ClearAsync(s));
        self.set(s, |f| f.async_rendered = false);
    }
    fn clear_deinterlace_rendered(&self, s: u32) {
        self.record(Event::ClearDeinterlace(s));
        self.set(s, |f| f.deinterlace_rendered = false);
    }
}

fn plain() -> Fields {
    Fields {
        source_type: TYPE_INPUT,
        flags: VIDEO,
        data: true,
        video_tick: true,
        ..Fields::default()
    }
}

use Event::*;

/// The reads of a tick with nothing to do, up to the edges.
fn head(flags_read_twice: bool) -> Vec<Event> {
    let mut log = vec![Valid(Some(SOURCE)), Type(SOURCE), Flags(SOURCE)];
    if flags_read_twice {
        log.push(Flags(SOURCE));
    }
    log.extend([DeferCount(SOURCE), HasTexrender(SOURCE)]);
    log
}

/// The reads and calls of a tick from the plugin's callback on.
fn tail(calls: bool) -> Vec<Event> {
    let mut log = vec![HasData(SOURCE), HasVideoTick(SOURCE)];
    if calls {
        log.push(VideoTick(SOURCE, SECONDS));
    }
    log.extend([ClearAsync(SOURCE), ClearDeinterlace(SOURCE)]);
    log
}

fn quiet_edges() -> Vec<Event> {
    vec![
        ShowRefs(SOURCE),
        Showing(SOURCE),
        ActivateRefs(SOURCE),
        Active(SOURCE),
    ]
}

#[test]
fn a_null_source_returns_after_the_check() {
    let model = Model::new(plain(), 0);
    video_tick(&model, None, SECONDS);
    assert_eq!(model.log(), [Valid(None)]);
}

#[test]
fn a_plain_source_reads_every_field_once_in_order() {
    let model = Model::new(plain(), 2);
    model.tick();
    let mut expected = head(true);
    expected.extend(quiet_edges());
    expected.extend(tail(true));
    assert_eq!(model.log(), expected);
}

#[test]
fn a_transition_ticks_with_the_seconds() {
    let model = Model::new(
        Fields {
            source_type: TYPE_TRANSITION,
            ..plain()
        },
        0,
    );
    model.tick();
    let log = model.log();
    assert_eq!(
        log[..4],
        [
            Valid(Some(SOURCE)),
            Type(SOURCE),
            TransitionTick(SOURCE, SECONDS),
            Flags(SOURCE)
        ]
    );
    // Only for the transition type.
    for source_type in [TYPE_INPUT, TYPE_FILTER, 3, -1] {
        let model = Model::new(
            Fields {
                source_type,
                ..plain()
            },
            0,
        );
        model.tick();
        assert!(!model.log().iter().any(|e| matches!(e, TransitionTick(..))));
    }
}

#[test]
fn the_output_flags_are_read_again_after_async_tick() {
    // async_tick() drops the async flag and sets the media one: the media
    // step sees the new flags.
    let model = Model::new(
        Fields {
            flags: VIDEO | ASYNC,
            ..plain()
        },
        0,
    )
    .hook(AsyncTick(SOURCE), |m| {
        m.get_mut(&SOURCE).unwrap().flags = VIDEO | CONTROLLABLE_MEDIA;
    });
    model.tick();
    let log = model.log();
    assert_eq!(
        log[..7],
        [
            Valid(Some(SOURCE)),
            Type(SOURCE),
            Flags(SOURCE),
            AsyncTick(SOURCE),
            Flags(SOURCE),
            Media(SOURCE),
            DeferCount(SOURCE)
        ]
    );

    // And the other way: a media flag dropped by async_tick() skips it.
    let model = Model::new(
        Fields {
            flags: VIDEO | ASYNC | CONTROLLABLE_MEDIA,
            ..plain()
        },
        0,
    )
    .hook(AsyncTick(SOURCE), |m| {
        m.get_mut(&SOURCE).unwrap().flags = VIDEO;
    });
    model.tick();
    assert!(!model.log().contains(&Media(SOURCE)));
}

#[test]
fn the_media_step_runs_alone_for_its_flag() {
    let model = Model::new(
        Fields {
            flags: VIDEO | CONTROLLABLE_MEDIA,
            ..plain()
        },
        0,
    );
    model.tick();
    let log = model.log();
    assert_eq!(
        log[..6],
        [
            Valid(Some(SOURCE)),
            Type(SOURCE),
            Flags(SOURCE),
            Flags(SOURCE),
            Media(SOURCE),
            DeferCount(SOURCE)
        ]
    );
}

#[test]
fn a_deferred_update_runs_for_a_count_above_zero() {
    for (defer, runs) in [(1, true), (7, true), (0, false), (-1, false)] {
        let model = Model::new(Fields { defer, ..plain() }, 0);
        model.tick();
        let log = model.log();
        let at = log.iter().position(|e| *e == DeferCount(SOURCE)).unwrap();
        assert_eq!(log[at + 1] == DeferredUpdate(SOURCE), runs, "{defer}");
        assert_eq!(log.contains(&DeferredUpdate(SOURCE)), runs, "{defer}");
    }
}

#[test]
fn the_filter_texrender_is_reset_only_when_set() {
    let model = Model::new(
        Fields {
            texrender: true,
            ..plain()
        },
        0,
    );
    model.tick();
    let log = model.log();
    let at = log.iter().position(|e| *e == HasTexrender(SOURCE)).unwrap();
    assert_eq!(log[at + 1], ResetTexrender(SOURCE));
    assert_eq!(log[at + 2], ShowRefs(SOURCE));

    let model = Model::new(plain(), 0);
    model.tick();
    assert!(!model.log().contains(&ResetTexrender(SOURCE)));
}

#[test]
fn a_show_edge_shows_the_source_then_its_filters_last_to_first() {
    let model = Model::new(
        Fields {
            show_refs: 1,
            ..plain()
        },
        3,
    );
    model.tick();
    let mut expected = head(true);
    expected.extend([
        ShowRefs(SOURCE),
        Showing(SOURCE),
        Show(SOURCE),
        LockFilters(SOURCE),
        FilterCount(SOURCE),
        FilterGetRef(SOURCE, 2),
        FilterGetRef(SOURCE, 1),
        FilterGetRef(SOURCE, 0),
        UnlockFilters(SOURCE),
        Show(3),
        ReleaseFilter(3),
        Show(2),
        ReleaseFilter(2),
        Show(1),
        ReleaseFilter(1),
        SetShowing(SOURCE, true),
        ActivateRefs(SOURCE),
        Active(SOURCE),
    ]);
    expected.extend(tail(true));
    assert_eq!(model.log(), expected);
    assert!(model.fields(SOURCE).showing);
    // The filters' own fields are not touched.
    assert!(!model.fields(1).showing);
}

#[test]
fn a_hide_edge_hides_the_source_then_its_filters_last_to_first() {
    let model = Model::new(
        Fields {
            show_refs: 0,
            showing: true,
            ..plain()
        },
        2,
    );
    model.tick();
    let log = model.log();
    let at = log.iter().position(|e| *e == Showing(SOURCE)).unwrap();
    assert_eq!(
        log[at + 1..at + 12],
        [
            Hide(SOURCE),
            LockFilters(SOURCE),
            FilterCount(SOURCE),
            FilterGetRef(SOURCE, 1),
            FilterGetRef(SOURCE, 0),
            UnlockFilters(SOURCE),
            Hide(2),
            ReleaseFilter(2),
            Hide(1),
            ReleaseFilter(1),
            SetShowing(SOURCE, false),
        ]
    );
    assert!(!model.fields(SOURCE).showing);
}

#[test]
fn an_activate_and_a_deactivate_edge_walk_the_filters_last_to_first() {
    let model = Model::new(
        Fields {
            activate_refs: 2,
            ..plain()
        },
        2,
    );
    model.tick();
    let log = model.log();
    let at = log.iter().position(|e| *e == Active(SOURCE)).unwrap();
    assert_eq!(
        log[at + 1..at + 12],
        [
            Activate(SOURCE),
            LockFilters(SOURCE),
            FilterCount(SOURCE),
            FilterGetRef(SOURCE, 1),
            FilterGetRef(SOURCE, 0),
            UnlockFilters(SOURCE),
            Activate(2),
            ReleaseFilter(2),
            Activate(1),
            ReleaseFilter(1),
            SetActive(SOURCE, true),
        ]
    );
    assert!(model.fields(SOURCE).active);

    let model = Model::new(
        Fields {
            active: true,
            ..plain()
        },
        2,
    );
    model.tick();
    let log = model.log();
    let at = log.iter().position(|e| *e == Active(SOURCE)).unwrap();
    assert_eq!(
        log[at + 1..at + 12],
        [
            Deactivate(SOURCE),
            LockFilters(SOURCE),
            FilterCount(SOURCE),
            FilterGetRef(SOURCE, 1),
            FilterGetRef(SOURCE, 0),
            UnlockFilters(SOURCE),
            Deactivate(2),
            ReleaseFilter(2),
            Deactivate(1),
            ReleaseFilter(1),
            SetActive(SOURCE, false),
        ]
    );
    assert!(!model.fields(SOURCE).active);
}

#[test]
fn the_activate_count_is_loaded_after_the_show_edge() {
    // A show callback raises the activate count: the source activates in
    // the same tick.
    let model = Model::new(
        Fields {
            show_refs: 1,
            ..plain()
        },
        0,
    )
    .hook(Show(SOURCE), |m| {
        m.get_mut(&SOURCE).unwrap().activate_refs = 1;
    });
    model.tick();
    let log = model.log();
    let show = log.iter().position(|e| *e == Show(SOURCE)).unwrap();
    let load = log.iter().position(|e| *e == ActivateRefs(SOURCE)).unwrap();
    assert!(show < load);
    assert_eq!(
        log[show + 1..show + 11],
        [
            LockFilters(SOURCE),
            FilterCount(SOURCE),
            UnlockFilters(SOURCE),
            SetShowing(SOURCE, true),
            ActivateRefs(SOURCE),
            Active(SOURCE),
            Activate(SOURCE),
            LockFilters(SOURCE),
            FilterCount(SOURCE),
            UnlockFilters(SOURCE),
        ]
    );
    assert!(model.fields(SOURCE).active);

    // A hide callback drops it: the source deactivates in the same tick.
    let model = Model::new(
        Fields {
            showing: true,
            active: true,
            activate_refs: 1,
            ..plain()
        },
        0,
    )
    .hook(Hide(SOURCE), |m| {
        m.get_mut(&SOURCE).unwrap().activate_refs = 0;
    });
    model.tick();
    assert!(model.log().contains(&Deactivate(SOURCE)));
    assert!(!model.fields(SOURCE).active);
}

#[test]
fn the_filter_count_is_read_after_the_sources_own_step() {
    // The source's show step removes the last filter: the walk sees one.
    let model = Model::new(
        Fields {
            show_refs: 1,
            ..plain()
        },
        2,
    )
    .hook(Show(SOURCE), |m| {
        m.get_mut(&SOURCE).unwrap().filters.pop();
    });
    model.tick();
    let log = model.log();
    let at = log.iter().position(|e| *e == Show(SOURCE)).unwrap();
    assert_eq!(
        log[at + 1..at + 8],
        [
            LockFilters(SOURCE),
            FilterCount(SOURCE),
            FilterGetRef(SOURCE, 0),
            UnlockFilters(SOURCE),
            Show(1),
            ReleaseFilter(1),
            SetShowing(SOURCE, true),
        ]
    );
}

#[test]
fn no_edge_reads_no_filters() {
    for (refs, flag) in [(0, false), (1, true), (-1, true), (5, true)] {
        let model = Model::new(
            Fields {
                show_refs: refs,
                showing: flag,
                activate_refs: refs,
                active: flag,
                ..plain()
            },
            2,
        );
        model.tick();
        let log = model.log();
        assert!(
            !log.iter().any(|e| matches!(
                e,
                LockFilters(_) | FilterCount(_) | FilterGetRef(..) | SetShowing(..) | SetActive(..)
            )),
            "{refs}"
        );
    }
}

#[test]
fn a_negative_count_shows_and_activates() {
    let model = Model::new(
        Fields {
            show_refs: -1,
            activate_refs: -1,
            ..plain()
        },
        0,
    );
    model.tick();
    assert!(model.fields(SOURCE).showing);
    assert!(model.fields(SOURCE).active);
}

#[test]
fn the_plugin_tick_needs_data_and_a_callback() {
    for (data, callback) in [(true, true), (false, true), (true, false), (false, false)] {
        let model = Model::new(
            Fields {
                data,
                video_tick: callback,
                ..plain()
            },
            0,
        );
        model.tick();
        let mut expected = head(true);
        expected.extend(quiet_edges());
        expected.extend(tail(data && callback));
        assert_eq!(model.log(), expected, "{data} {callback}");
    }
}

#[test]
fn the_rendered_flags_are_cleared_last() {
    // The plugin sets both flags from its callback: they are cleared after.
    let model = Model::new(
        Fields {
            async_rendered: true,
            deinterlace_rendered: true,
            ..plain()
        },
        0,
    )
    .hook(VideoTick(SOURCE, SECONDS), |m| {
        let f = m.get_mut(&SOURCE).unwrap();
        f.async_rendered = true;
        f.deinterlace_rendered = true;
    });
    model.tick();
    let log = model.log();
    assert_eq!(
        log[log.len() - 3..],
        [
            VideoTick(SOURCE, SECONDS),
            ClearAsync(SOURCE),
            ClearDeinterlace(SOURCE)
        ]
    );
    let fields = model.fields(SOURCE);
    assert!(!fields.async_rendered);
    assert!(!fields.deinterlace_rendered);
}

#[test]
fn every_step_together_in_order() {
    let model = Model::new(
        Fields {
            source_type: TYPE_TRANSITION,
            flags: VIDEO | ASYNC | CONTROLLABLE_MEDIA,
            defer: 1,
            texrender: true,
            show_refs: 1,
            activate_refs: 1,
            ..plain()
        },
        1,
    );
    model.tick();
    assert_eq!(
        model.log(),
        [
            Valid(Some(SOURCE)),
            Type(SOURCE),
            TransitionTick(SOURCE, SECONDS),
            Flags(SOURCE),
            AsyncTick(SOURCE),
            Flags(SOURCE),
            Media(SOURCE),
            DeferCount(SOURCE),
            DeferredUpdate(SOURCE),
            HasTexrender(SOURCE),
            ResetTexrender(SOURCE),
            ShowRefs(SOURCE),
            Showing(SOURCE),
            Show(SOURCE),
            LockFilters(SOURCE),
            FilterCount(SOURCE),
            FilterGetRef(SOURCE, 0),
            UnlockFilters(SOURCE),
            Show(1),
            ReleaseFilter(1),
            SetShowing(SOURCE, true),
            ActivateRefs(SOURCE),
            Active(SOURCE),
            Activate(SOURCE),
            LockFilters(SOURCE),
            FilterCount(SOURCE),
            FilterGetRef(SOURCE, 0),
            UnlockFilters(SOURCE),
            Activate(1),
            ReleaseFilter(1),
            SetActive(SOURCE, true),
            HasData(SOURCE),
            HasVideoTick(SOURCE),
            VideoTick(SOURCE, SECONDS),
            ClearAsync(SOURCE),
            ClearDeinterlace(SOURCE),
        ]
    );
}

#[test]
fn edge_pass_alone_runs_one_edge() {
    let model = Model::new(
        Fields {
            activate_refs: 1,
            show_refs: 1,
            ..plain()
        },
        1,
    );
    edge_pass(&model, SOURCE, Pass::Activate);
    assert_eq!(
        model.log(),
        [
            ActivateRefs(SOURCE),
            Active(SOURCE),
            Activate(SOURCE),
            LockFilters(SOURCE),
            FilterCount(SOURCE),
            FilterGetRef(SOURCE, 0),
            UnlockFilters(SOURCE),
            Activate(1),
            ReleaseFilter(1),
            SetActive(SOURCE, true),
        ]
    );
    // The show flag is left alone.
    assert!(!model.fields(SOURCE).showing);
}

#[test]
fn a_filter_removed_by_a_filters_step_is_still_stepped_once() {
    // #6497: filter 2's step removes filter 1, which the walk has not
    // reached yet (another thread doing obs_source_filter_remove() while
    // the walk is in a callback). The walk steps every filter it found when
    // it began, each once, never the shrunk list's entries again.
    for pass in [Pass::Show, Pass::Activate] {
        let (fields, on, expected) = match pass {
            Pass::Show => (
                Fields {
                    show_refs: 1,
                    ..plain()
                },
                Show(2),
                [Show(2), Show(1)],
            ),
            Pass::Activate => (
                Fields {
                    activate_refs: 1,
                    ..plain()
                },
                Activate(2),
                [Activate(2), Activate(1)],
            ),
        };
        let model = Model::new(fields, 2).hook(on, |m| {
            m.get_mut(&SOURCE).unwrap().filters.retain(|&f| f != 1);
        });
        model.tick();
        let steps: Vec<Event> = model
            .log()
            .into_iter()
            .filter(|e| matches!(e, Show(1 | 2) | Activate(1 | 2)))
            .collect();
        assert_eq!(steps, expected, "{pass:?}");
    }
}

#[test]
fn every_reference_the_walk_takes_is_released() {
    let model = Model::new(
        Fields {
            show_refs: 1,
            activate_refs: 1,
            ..plain()
        },
        3,
    );
    model.tick();
    for f in 1..=3 {
        assert_eq!(model.fields(f).refs, 0, "{f}");
    }
    assert!(!model.fields(SOURCE).locked);
    let log = model.log();
    assert_eq!(
        log.iter().filter(|e| matches!(e, FilterGetRef(..))).count(),
        6
    );
    assert_eq!(
        log.iter().filter(|e| matches!(e, ReleaseFilter(_))).count(),
        6
    );
}

#[test]
fn a_filter_with_no_reference_left_is_skipped() {
    // Filter 2 is being destroyed on another thread (its last reference is
    // gone, it is not out of the list yet): no step, no release.
    let model = Model::new(
        Fields {
            show_refs: 1,
            ..plain()
        },
        3,
    );
    model.set(2, |f| f.gone = true);
    model.tick();
    let log = model.log();
    let at = log.iter().position(|e| *e == Show(SOURCE)).unwrap();
    assert_eq!(
        log[at + 1..at + 12],
        [
            LockFilters(SOURCE),
            FilterCount(SOURCE),
            FilterGetRef(SOURCE, 2),
            FilterGetRef(SOURCE, 1),
            FilterGetRef(SOURCE, 0),
            UnlockFilters(SOURCE),
            Show(3),
            ReleaseFilter(3),
            Show(1),
            ReleaseFilter(1),
            SetShowing(SOURCE, true),
        ]
    );
}
