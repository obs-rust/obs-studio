//! Tier 1: `obs_source::video_render_draws` over a recording model of a
//! source, its filters and the graphics state: `filter_mutex`,
//! `filters.array[0]`, the references, `rendering_filter`,
//! `info.output_flags`, `filter_parent`, `filters.num`, `context.data`, the
//! linear sRGB flag and the current effect, and the calls
//! (`obs_source_video_render()`, `obs_source_default_render()` and
//! `source_render()`), one access at a time. Hooks change the model from
//! inside a call, as a plugin or another thread can, so a value read once
//! too often, too early or too late shows: the first filter read under the
//! lock, `rendering_filter` set while the filter draws, the output flags
//! read once, `filters.num` read only for a source that is not a filter,
//! `context.data` read only off the default route, and the linear sRGB
//! flag restored to what it was before the draw.
use obs_source::render_route::{FLAG_CUSTOM_DRAW, FLAG_SRGB, FLAG_VIDEO};
use obs_source::video_render_draws::{Host, main_render, render_filters};
use std::cell::RefCell;
use std::collections::BTreeMap;

/// The source is token 0; its filters are 1, 2, ...
const SOURCE: u32 = 0;
/// The current effect's token.
const EFFECT: u32 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Lock(u32),
    FirstFilter(u32),
    GetRef(Option<u32>),
    Unlock(u32),
    SetRendering(u32, bool),
    VideoRender(Option<u32>),
    Release(Option<u32>),
    Flags(u32),
    HasFilterParent(u32),
    HasFilters(u32),
    LinearSrgb,
    SetLinearSrgb(bool),
    DefaultRender(u32),
    HasData(u32),
    CurrentEffect,
    SourceRender(u32, Option<u32>),
}

#[derive(Debug, Clone, Default)]
struct Fields {
    flags: u32,
    filter_parent: bool,
    filters: Vec<u32>,
    data: bool,
    rendering_filter: bool,
    /// `obs_source_get_ref()` gives NULL.
    dying: bool,
    refs: i64,
}

#[derive(Debug, Clone, Default)]
struct Graphics {
    linear_srgb: bool,
    effect: Option<u32>,
    locked: bool,
}

/// What a hook does to the model when its call is made.
type Hook = Box<dyn Fn(&mut BTreeMap<u32, Fields>, &mut Graphics)>;

/// What the model saw at a draw: the source's parent's `rendering_filter`,
/// the linear sRGB flag and whether `filter_mutex` was held.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Seen {
    rendering_filter: bool,
    linear_srgb: bool,
    locked: bool,
}

struct Model {
    sources: RefCell<BTreeMap<u32, Fields>>,
    graphics: RefCell<Graphics>,
    log: RefCell<Vec<Event>>,
    seen: RefCell<Vec<Seen>>,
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
                    flags: FLAG_VIDEO,
                    filter_parent: true,
                    data: true,
                    ..Fields::default()
                },
            );
        }
        sources.insert(SOURCE, source);
        Self {
            sources: RefCell::new(sources),
            graphics: RefCell::new(Graphics {
                linear_srgb: true,
                effect: Some(EFFECT),
                locked: false,
            }),
            log: RefCell::new(Vec::new()),
            seen: RefCell::new(Vec::new()),
            hooks: Vec::new(),
        }
    }

    fn hook(
        mut self,
        on: Event,
        hook: impl Fn(&mut BTreeMap<u32, Fields>, &mut Graphics) + 'static,
    ) -> Self {
        self.hooks.push((on, Box::new(hook)));
        self
    }

    fn record(&self, event: Event) {
        self.log.borrow_mut().push(event);
        for (on, hook) in &self.hooks {
            if *on == event {
                hook(
                    &mut self.sources.borrow_mut(),
                    &mut self.graphics.borrow_mut(),
                );
            }
        }
    }

    fn see(&self) {
        let g = self.graphics.borrow();
        self.seen.borrow_mut().push(Seen {
            rendering_filter: self.sources.borrow()[&SOURCE].rendering_filter,
            linear_srgb: g.linear_srgb,
            locked: g.locked,
        });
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

    fn seen(&self) -> Vec<Seen> {
        self.seen.borrow().clone()
    }

    fn fields(&self, s: u32) -> Fields {
        self.sources.borrow()[&s].clone()
    }

    fn linear_srgb_now(&self) -> bool {
        self.graphics.borrow().linear_srgb
    }

    fn filters(&self) {
        render_filters(self, SOURCE);
    }

    fn main(&self) {
        main_render(self, SOURCE);
    }
}

impl Host for Model {
    type Source = u32;
    type Effect = u32;

    fn lock_filters(&self, s: u32) {
        assert!(!self.graphics.borrow().locked, "locked twice");
        self.graphics.borrow_mut().locked = true;
        self.record(Event::Lock(s));
    }
    fn first_filter(&self, s: u32) -> Option<u32> {
        self.record(Event::FirstFilter(s));
        self.get(s, |f| f.filters.first().copied())
    }
    fn get_ref(&self, s: Option<u32>) -> Option<u32> {
        self.record(Event::GetRef(s));
        let s = s?;
        if self.get(s, |f| f.dying) {
            return None;
        }
        self.set(s, |f| f.refs += 1);
        Some(s)
    }
    fn unlock_filters(&self, s: u32) {
        assert!(self.graphics.borrow().locked, "unlocked without the lock");
        self.graphics.borrow_mut().locked = false;
        self.record(Event::Unlock(s));
    }
    fn set_rendering_filter(&self, s: u32, rendering: bool) {
        self.set(s, |f| f.rendering_filter = rendering);
        self.record(Event::SetRendering(s, rendering));
    }
    fn video_render(&self, s: Option<u32>) {
        self.see();
        self.record(Event::VideoRender(s));
    }
    fn release(&self, s: Option<u32>) {
        if let Some(s) = s {
            self.set(s, |f| f.refs -= 1);
        }
        self.record(Event::Release(s));
    }
    fn output_flags(&self, s: u32) -> u32 {
        self.record(Event::Flags(s));
        self.get(s, |f| f.flags)
    }
    fn has_filter_parent(&self, s: u32) -> bool {
        self.record(Event::HasFilterParent(s));
        self.get(s, |f| f.filter_parent)
    }
    fn has_filters(&self, s: u32) -> bool {
        self.record(Event::HasFilters(s));
        self.get(s, |f| !f.filters.is_empty())
    }
    fn linear_srgb(&self) -> bool {
        let value = self.graphics.borrow().linear_srgb;
        self.record(Event::LinearSrgb);
        value
    }
    fn set_linear_srgb(&self, linear_srgb: bool) {
        self.graphics.borrow_mut().linear_srgb = linear_srgb;
        self.record(Event::SetLinearSrgb(linear_srgb));
    }
    fn default_render(&self, s: u32) {
        self.see();
        self.record(Event::DefaultRender(s));
    }
    fn has_data(&self, s: u32) -> bool {
        self.record(Event::HasData(s));
        self.get(s, |f| f.data)
    }
    fn current_effect(&self) -> Option<u32> {
        let value = self.graphics.borrow().effect;
        self.record(Event::CurrentEffect);
        value
    }
    fn source_render(&self, s: u32, effect: Option<u32>) {
        self.see();
        self.record(Event::SourceRender(s, effect));
    }
}

fn plain() -> Fields {
    Fields {
        flags: FLAG_VIDEO,
        data: true,
        ..Fields::default()
    }
}

// --- obs_source_render_filters() ------------------------------------------

#[test]
fn the_first_filter_is_referenced_under_the_lock_and_drawn() {
    let m = Model::new(plain(), 2);
    m.filters();
    use Event::*;
    assert_eq!(
        m.log(),
        [
            Lock(SOURCE),
            HasFilters(SOURCE),
            FirstFilter(SOURCE),
            GetRef(Some(1)),
            Unlock(SOURCE),
            SetRendering(SOURCE, true),
            VideoRender(Some(1)),
            SetRendering(SOURCE, false),
            Release(Some(1)),
        ]
    );
}

#[test]
fn the_filter_draws_with_rendering_filter_set_and_the_lock_free() {
    let m = Model::new(plain(), 1);
    m.filters();
    assert_eq!(
        m.seen(),
        [Seen {
            rendering_filter: true,
            linear_srgb: true,
            locked: false,
        }]
    );
    assert!(!m.fields(SOURCE).rendering_filter);
}

#[test]
fn the_reference_is_held_while_the_filter_draws_and_given_back() {
    // held during the draw (a hook sees it), given back after
    let m = Model::new(plain(), 1).hook(Event::VideoRender(Some(1)), |s, _| {
        assert_eq!(s[&1].refs, 1);
    });
    m.filters();
    assert_eq!(m.fields(1).refs, 0);
}

#[test]
fn a_filter_being_destroyed_draws_null() {
    let m = Model::new(plain(), 1);
    m.set(1, |f| f.dying = true);
    m.filters();
    use Event::*;
    assert_eq!(
        m.log(),
        [
            Lock(SOURCE),
            HasFilters(SOURCE),
            FirstFilter(SOURCE),
            GetRef(Some(1)),
            Unlock(SOURCE),
            SetRendering(SOURCE, true),
            VideoRender(None),
            SetRendering(SOURCE, false),
            Release(None),
        ]
    );
    assert_eq!(m.fields(1).refs, 0);
}

#[test]
fn no_filter_left_under_the_lock_draws_the_source_itself() {
    // The draw route saw a filter, but the only one was removed before the
    // lock (#7746): the count is read again under it, the lock is given
    // back, and the source draws itself instead of drawing nothing.
    let m = Model::new(plain(), 0);
    m.filters();
    use Event::*;
    assert_eq!(
        m.log(),
        [
            Lock(SOURCE),
            HasFilters(SOURCE),
            Unlock(SOURCE),
            Flags(SOURCE),
            HasFilterParent(SOURCE),
            HasFilters(SOURCE),
            LinearSrgb,
            SetLinearSrgb(false),
            DefaultRender(SOURCE),
            SetLinearSrgb(true),
        ]
    );
    assert!(!m.fields(SOURCE).rendering_filter);
}

#[test]
fn the_first_filter_is_read_once_under_the_lock() {
    // Another filter moves to the front once the lock is free: the draw and
    // the release keep the one referenced.
    let m = Model::new(plain(), 2).hook(Event::Unlock(SOURCE), |s, _| {
        s.get_mut(&SOURCE).unwrap().filters.reverse();
    });
    m.filters();
    use Event::*;
    let log = m.log();
    assert_eq!(log.iter().filter(|e| **e == FirstFilter(SOURCE)).count(), 1);
    assert!(log.contains(&VideoRender(Some(1))));
    assert_eq!(log.last(), Some(&Release(Some(1))));
    assert_eq!(m.fields(1).refs, 0);
    assert_eq!(m.fields(2).refs, 0);
}

#[test]
fn rendering_filter_is_cleared_even_when_the_draw_changed_it() {
    let m = Model::new(plain(), 1).hook(Event::VideoRender(Some(1)), |s, _| {
        s.get_mut(&SOURCE).unwrap().rendering_filter = true;
    });
    m.set(SOURCE, |f| f.rendering_filter = true);
    m.filters();
    assert!(!m.fields(SOURCE).rendering_filter);
}

#[test]
fn render_filters_reads_no_other_field() {
    let m = Model::new(plain(), 1);
    m.filters();
    for e in m.log() {
        assert!(
            !matches!(
                e,
                Event::Flags(_)
                    | Event::HasFilterParent(_)
                    | Event::HasData(_)
                    | Event::LinearSrgb
                    | Event::SetLinearSrgb(_)
                    | Event::CurrentEffect
            ),
            "{e:?}"
        );
    }
}

// --- obs_source_main_render() ---------------------------------------------

#[test]
fn a_plain_source_draws_through_the_default_render() {
    let m = Model::new(plain(), 0);
    m.main();
    use Event::*;
    assert_eq!(
        m.log(),
        [
            Flags(SOURCE),
            HasFilterParent(SOURCE),
            HasFilters(SOURCE),
            LinearSrgb,
            SetLinearSrgb(false),
            DefaultRender(SOURCE),
            SetLinearSrgb(true),
        ]
    );
    assert!(!m.seen()[0].linear_srgb);
    assert!(m.linear_srgb_now());
}

#[test]
fn an_srgb_aware_source_leaves_the_flag_alone() {
    for linear in [false, true] {
        let m = Model::new(
            Fields {
                flags: FLAG_VIDEO | FLAG_SRGB,
                ..plain()
            },
            0,
        );
        m.graphics.borrow_mut().linear_srgb = linear;
        m.main();
        use Event::*;
        assert_eq!(
            m.log(),
            [
                Flags(SOURCE),
                HasFilterParent(SOURCE),
                HasFilters(SOURCE),
                DefaultRender(SOURCE),
            ]
        );
        assert_eq!(m.seen()[0].linear_srgb, linear);
        assert_eq!(m.linear_srgb_now(), linear);
    }
}

#[test]
fn a_custom_draw_gets_no_effect_and_never_asks_for_one() {
    let m = Model::new(
        Fields {
            flags: FLAG_VIDEO | FLAG_CUSTOM_DRAW,
            ..plain()
        },
        0,
    );
    m.main();
    use Event::*;
    assert_eq!(
        m.log(),
        [
            Flags(SOURCE),
            HasFilterParent(SOURCE),
            HasFilters(SOURCE),
            LinearSrgb,
            SetLinearSrgb(false),
            HasData(SOURCE),
            SourceRender(SOURCE, None),
            SetLinearSrgb(true),
        ]
    );
}

#[test]
fn a_source_with_filters_gets_the_current_effect() {
    let m = Model::new(plain(), 1);
    m.main();
    use Event::*;
    assert_eq!(
        m.log(),
        [
            Flags(SOURCE),
            HasFilterParent(SOURCE),
            HasFilters(SOURCE),
            LinearSrgb,
            SetLinearSrgb(false),
            HasData(SOURCE),
            CurrentEffect,
            SourceRender(SOURCE, Some(EFFECT)),
            SetLinearSrgb(true),
        ]
    );
}

#[test]
fn a_null_current_effect_is_passed_on() {
    let m = Model::new(plain(), 1);
    m.graphics.borrow_mut().effect = None;
    m.main();
    assert!(m.log().contains(&Event::SourceRender(SOURCE, None)));
}

#[test]
fn a_filter_never_reads_its_filter_count() {
    let m = Model::new(
        Fields {
            filter_parent: true,
            ..plain()
        },
        1,
    );
    m.main();
    use Event::*;
    assert_eq!(
        m.log(),
        [
            Flags(SOURCE),
            HasFilterParent(SOURCE),
            LinearSrgb,
            SetLinearSrgb(false),
            HasData(SOURCE),
            CurrentEffect,
            SourceRender(SOURCE, Some(EFFECT)),
            SetLinearSrgb(true),
        ]
    );
}

#[test]
fn without_data_nothing_is_drawn_and_the_flag_is_restored() {
    for custom in [false, true] {
        let flags = if custom {
            FLAG_VIDEO | FLAG_CUSTOM_DRAW
        } else {
            FLAG_VIDEO
        };
        let m = Model::new(
            Fields {
                flags,
                data: false,
                ..plain()
            },
            1,
        );
        m.main();
        use Event::*;
        assert_eq!(
            m.log(),
            [
                Flags(SOURCE),
                HasFilterParent(SOURCE),
                HasFilters(SOURCE),
                LinearSrgb,
                SetLinearSrgb(false),
                HasData(SOURCE),
                SetLinearSrgb(true),
            ]
        );
    }
}

#[test]
fn the_default_render_reads_no_data() {
    // obs_source_default_render() checks the data itself.
    let m = Model::new(
        Fields {
            data: false,
            ..plain()
        },
        0,
    );
    m.main();
    assert!(!m.log().contains(&Event::HasData(SOURCE)));
    assert!(m.log().contains(&Event::DefaultRender(SOURCE)));
}

#[test]
fn the_output_flags_are_read_once() {
    // The flags turn sRGB aware and custom draw once saved: the draw and
    // the restore still follow the first read.
    let m = Model::new(plain(), 1).hook(Event::LinearSrgb, |s, _| {
        s.get_mut(&SOURCE).unwrap().flags = FLAG_VIDEO | FLAG_SRGB | FLAG_CUSTOM_DRAW;
    });
    m.main();
    use Event::*;
    let log = m.log();
    assert_eq!(log.iter().filter(|e| **e == Flags(SOURCE)).count(), 1);
    assert!(log.contains(&SourceRender(SOURCE, Some(EFFECT))));
    assert_eq!(log.last(), Some(&SetLinearSrgb(true)));
}

#[test]
fn the_default_route_is_decided_before_the_flag_is_saved() {
    // filter_parent and filters change once the flag is read: the route
    // keeps the values read before.
    let m = Model::new(plain(), 0).hook(Event::LinearSrgb, |s, _| {
        let f = s.get_mut(&SOURCE).unwrap();
        f.filter_parent = true;
        f.filters = vec![1];
    });
    m.main();
    assert!(m.log().contains(&Event::DefaultRender(SOURCE)));
    let m = Model::new(plain(), 1).hook(Event::LinearSrgb, |s, _| {
        let f = s.get_mut(&SOURCE).unwrap();
        f.filters.clear();
    });
    m.main();
    assert!(!m.log().contains(&Event::DefaultRender(SOURCE)));
    assert!(m.log().contains(&Event::SourceRender(SOURCE, Some(EFFECT))));
}

#[test]
fn the_data_is_read_after_the_flag_is_cleared() {
    // The data goes away while the flag is cleared: nothing is drawn.
    let m = Model::new(plain(), 1).hook(Event::SetLinearSrgb(false), |s, _| {
        s.get_mut(&SOURCE).unwrap().data = false;
    });
    m.main();
    use Event::*;
    assert!(
        !m.log()
            .iter()
            .any(|e| matches!(e, SourceRender(..) | CurrentEffect))
    );
    assert_eq!(m.log().last(), Some(&SetLinearSrgb(true)));
}

#[test]
fn the_effect_is_read_after_the_data_right_before_the_draw() {
    let m = Model::new(plain(), 1).hook(Event::HasData(SOURCE), |_, g| {
        g.effect = Some(EFFECT + 1);
    });
    m.main();
    assert!(
        m.log()
            .contains(&Event::SourceRender(SOURCE, Some(EFFECT + 1)))
    );
}

#[test]
fn the_flag_is_set_back_to_what_it_was_before_the_draw() {
    for before in [false, true] {
        for during in [false, true] {
            // the draw sets the flag; the restore puts back the saved one
            let m = Model::new(plain(), 1).hook(
                Event::SourceRender(SOURCE, Some(EFFECT)),
                move |_, g| {
                    g.linear_srgb = during;
                },
            );
            m.graphics.borrow_mut().linear_srgb = before;
            m.main();
            assert_eq!(m.linear_srgb_now(), before);
            assert_eq!(m.log().last(), Some(&Event::SetLinearSrgb(before)));
        }
    }
}

#[test]
fn every_state_draws_at_most_once_and_restores_the_flag() {
    for bits in 0..64_u32 {
        let bit = |i: u32| bits & (1 << i) != 0;
        let mut flags = FLAG_VIDEO;
        if bit(0) {
            flags |= FLAG_CUSTOM_DRAW;
        }
        if bit(1) {
            flags |= FLAG_SRGB;
        }
        let m = Model::new(
            Fields {
                flags,
                filter_parent: bit(2),
                data: bit(4),
                ..plain()
            },
            usize::from(bit(3)),
        );
        m.graphics.borrow_mut().linear_srgb = bit(5);
        m.main();
        let log = m.log();
        let draws: Vec<_> = log
            .iter()
            .filter(|e| matches!(e, Event::DefaultRender(_) | Event::SourceRender(..)))
            .collect();
        let default = !bit(2) && !bit(3) && !bit(0);
        let want = usize::from(default || bit(4));
        assert_eq!(draws.len(), want, "{bits:#b}: {log:?}");
        if default {
            assert_eq!(draws[0], &Event::DefaultRender(SOURCE), "{bits:#b}");
        } else if bit(4) {
            let effect = if bit(0) { None } else { Some(EFFECT) };
            assert_eq!(draws[0], &Event::SourceRender(SOURCE, effect), "{bits:#b}");
        }
        assert_eq!(
            log.contains(&Event::HasFilters(SOURCE)),
            !bit(2),
            "{bits:#b}"
        );
        let sets = log
            .iter()
            .filter(|e| matches!(e, Event::SetLinearSrgb(_)))
            .count();
        assert_eq!(sets, if bit(1) { 0 } else { 2 }, "{bits:#b}");
        assert_eq!(m.linear_srgb_now(), bit(5), "{bits:#b}");
        for seen in m.seen() {
            assert_eq!(seen.linear_srgb, bit(1) && bit(5), "{bits:#b}");
        }
    }
}
