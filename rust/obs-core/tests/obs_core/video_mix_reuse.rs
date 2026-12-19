//! Safe mirrors of the texture-reuse decision in `obs-video-mix-reuse.c.h`
//! over a recording host: the target mix's key read order, the single mix
//! count read, the listed handles in order, the self-pointer stop, and the
//! first matching earlier mix. Pins the exact reads and writes the C makes
//! observable, including that `*idx` is written only on a match and that
//! handles are forwarded unchanged.
use obs_core::video_mix_reuse::{Host, can_reuse_mix_texture};
use std::collections::BTreeMap;

const SENTINEL: usize = 0xDEAD_BEEF_CAFE_BABE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MixFields {
    view: usize,
    render_space: i32,
    base_width: u32,
    base_height: u32,
    rendered: bool,
}

impl MixFields {
    const fn new(
        view: usize,
        render_space: i32,
        base_width: u32,
        base_height: u32,
        rendered: bool,
    ) -> Self {
        Self {
            view,
            render_space,
            base_width,
            base_height,
            rendered,
        }
    }

    fn key(view: usize) -> Self {
        Self::new(view, 1, 1920, 1080, true)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Count,
    At { index: usize, mix: usize },
    View(usize),
    RenderSpace(usize),
    BaseWidth(usize),
    BaseHeight(usize),
    Rendered(usize),
}

struct Fixture {
    mixes: BTreeMap<usize, MixFields>,
    list: Vec<usize>,
    events: Vec<Event>,
}

impl Fixture {
    fn new(mixes: &[(usize, MixFields)], list: &[usize]) -> Self {
        Self {
            mixes: mixes.iter().copied().collect(),
            list: list.to_vec(),
            events: Vec::new(),
        }
    }
}

impl Host for Fixture {
    type Mix = usize;

    fn mix_count(&mut self) -> usize {
        self.events.push(Event::Count);
        self.list.len()
    }

    fn mix_at(&mut self, index: usize) -> Self::Mix {
        let mix = self.list[index];
        self.events.push(Event::At { index, mix });
        mix
    }

    fn view(&mut self, mix: Self::Mix) -> usize {
        self.events.push(Event::View(mix));
        self.mixes[&mix].view
    }

    fn render_space(&mut self, mix: Self::Mix) -> i32 {
        self.events.push(Event::RenderSpace(mix));
        self.mixes[&mix].render_space
    }

    fn base_width(&mut self, mix: Self::Mix) -> u32 {
        self.events.push(Event::BaseWidth(mix));
        self.mixes[&mix].base_width
    }

    fn base_height(&mut self, mix: Self::Mix) -> u32 {
        self.events.push(Event::BaseHeight(mix));
        self.mixes[&mix].base_height
    }

    fn rendered(&mut self, mix: Self::Mix) -> bool {
        self.events.push(Event::Rendered(mix));
        self.mixes[&mix].rendered
    }
}

fn key_events(mix: usize) -> Vec<Event> {
    vec![
        Event::View(mix),
        Event::RenderSpace(mix),
        Event::BaseWidth(mix),
        Event::BaseHeight(mix),
        Event::Rendered(mix),
    ]
}

fn at_key_events(index: usize, mix: usize) -> Vec<Event> {
    let mut events = vec![Event::At { index, mix }];
    events.extend(key_events(mix));
    events
}

#[test]
fn empty_list_returns_false_and_leaves_idx_untouched() {
    let mut fixture = Fixture::new(&[(10, MixFields::key(0xA000))], &[]);
    let mut idx = SENTINEL;

    assert!(!can_reuse_mix_texture(&mut fixture, 10, &mut idx));
    assert_eq!(idx, SENTINEL);
    let mut expected = key_events(10);
    expected.push(Event::Count);
    assert_eq!(fixture.events, expected);
}

#[test]
fn target_key_is_read_before_the_count_and_the_count_once() {
    let target = MixFields::new(0xABCD, -3, 1280, 720, true);
    let other = MixFields::new(0x1234, 4, 64, 32, false);
    let mut fixture = Fixture::new(&[(77, target), (11, other)], &[11, 11]);
    let mut idx = SENTINEL;

    assert!(!can_reuse_mix_texture(&mut fixture, 77, &mut idx));
    assert_eq!(idx, SENTINEL);
    let mut expected = key_events(77);
    expected.push(Event::Count);
    expected.extend(at_key_events(0, 11));
    expected.extend(at_key_events(1, 11));
    assert_eq!(fixture.events, expected);
    assert_eq!(
        fixture
            .events
            .iter()
            .filter(|e| **e == Event::Count)
            .count(),
        1
    );
}

#[test]
fn first_matching_earlier_mix_wins_and_the_walk_stops() {
    let field = MixFields::key(0xA000);
    let mut fixture = Fixture::new(&[(10, field), (20, field), (30, field)], &[20, 30, 10]);
    let mut idx = SENTINEL;

    assert!(can_reuse_mix_texture(&mut fixture, 10, &mut idx));
    assert_eq!(idx, 0);
    let mut expected = key_events(10);
    expected.push(Event::Count);
    expected.extend(at_key_events(0, 20));
    assert_eq!(fixture.events, expected);
}

#[test]
fn earlier_entries_are_skipped_until_a_match_and_the_index_is_the_list_position() {
    let target = MixFields::key(0xA000);
    let mut other = MixFields::key(0xA000);
    other.rendered = true;
    let mismatch_view = MixFields::new(0xB000, 1, 1920, 1080, true);
    let mismatch_space = MixFields::new(0xA000, 2, 1920, 1080, true);
    let mut fixture = Fixture::new(
        &[
            (10, target),
            (20, mismatch_view),
            (30, mismatch_space),
            (40, other),
            (50, MixFields::key(0xA000)),
        ],
        &[20, 30, 40, 50, 10],
    );
    let mut idx = SENTINEL;

    assert!(can_reuse_mix_texture(&mut fixture, 10, &mut idx));
    assert_eq!(idx, 2);
    let mut expected = key_events(10);
    expected.push(Event::Count);
    expected.extend(at_key_events(0, 20));
    expected.extend(at_key_events(1, 30));
    expected.extend(at_key_events(2, 40));
    assert_eq!(fixture.events, expected);
}

#[test]
fn self_pointer_breaks_the_walk_before_later_matches() {
    let target = MixFields::key(0xA000);
    let other = MixFields::key(0xA000);
    let mut mismatch = MixFields::key(0xA000);
    mismatch.rendered = false;
    let mut fixture = Fixture::new(&[(10, target), (20, other), (30, mismatch)], &[30, 10, 20]);
    let mut idx = SENTINEL;

    assert!(!can_reuse_mix_texture(&mut fixture, 10, &mut idx));
    assert_eq!(idx, SENTINEL);
    let mut expected = key_events(10);
    expected.push(Event::Count);
    expected.extend(at_key_events(0, 30));
    expected.extend([Event::At { index: 1, mix: 10 }]);
    assert_eq!(fixture.events, expected);
}

#[test]
fn self_first_stops_without_reading_any_later_mix() {
    let target = MixFields::key(0xA000);
    let mut later = MixFields::key(0xA000);
    later.rendered = true;
    let mut fixture = Fixture::new(&[(10, target), (20, later)], &[10, 20]);
    let mut idx = SENTINEL;

    assert!(!can_reuse_mix_texture(&mut fixture, 10, &mut idx));
    assert_eq!(idx, SENTINEL);
    let mut expected = key_events(10);
    expected.push(Event::Count);
    expected.extend([Event::At { index: 0, mix: 10 }]);
    assert_eq!(fixture.events, expected);
}

#[test]
fn repeated_self_and_duplicate_entries_never_pass_the_self_pointer() {
    let target = MixFields::key(0xA000);
    let other = MixFields::key(0xA000);
    let mut fixture = Fixture::new(&[(10, target), (20, other)], &[10, 10, 20]);
    let mut idx = SENTINEL;

    assert!(!can_reuse_mix_texture(&mut fixture, 10, &mut idx));
    assert_eq!(idx, SENTINEL);
    let mut expected = key_events(10);
    expected.push(Event::Count);
    expected.extend([Event::At { index: 0, mix: 10 }]);
    assert_eq!(fixture.events, expected);
}

#[test]
fn duplicate_keys_and_duplicate_list_entries_return_the_first_listed_match() {
    let target = MixFields::key(0xA000);
    let first = MixFields::key(0xA000);
    let second = MixFields::key(0xA000);
    let mut fixture = Fixture::new(
        &[(10, target), (20, first), (30, second)],
        &[30, 20, 30, 10],
    );
    let mut idx = SENTINEL;

    assert!(can_reuse_mix_texture(&mut fixture, 10, &mut idx));
    assert_eq!(idx, 0);
    let mut expected = key_events(10);
    expected.push(Event::Count);
    expected.extend(at_key_events(0, 30));
    assert_eq!(fixture.events, expected);

    let mut fixture = Fixture::new(&[(10, target), (20, first)], &[20, 20, 10]);
    let mut idx = 7;
    assert!(can_reuse_mix_texture(&mut fixture, 10, &mut idx));
    assert_eq!(idx, 0);
    let mut expected = key_events(10);
    expected.push(Event::Count);
    expected.extend(at_key_events(0, 20));
    assert_eq!(fixture.events, expected);
}

#[test]
fn absent_target_walks_every_listed_mix_and_can_match_one() {
    let target = MixFields::key(0xA000);
    let mismatch = MixFields::new(0xB000, 1, 1920, 1080, true);
    let match_mix = MixFields::key(0xA000);

    let mut fixture = Fixture::new(&[(10, target), (20, mismatch), (30, mismatch)], &[20, 30]);
    let mut idx = SENTINEL;
    assert!(!can_reuse_mix_texture(&mut fixture, 10, &mut idx));
    assert_eq!(idx, SENTINEL);
    let mut expected = key_events(10);
    expected.push(Event::Count);
    expected.extend(at_key_events(0, 20));
    expected.extend(at_key_events(1, 30));
    assert_eq!(fixture.events, expected);

    let mut fixture = Fixture::new(
        &[
            (10, target),
            (20, mismatch),
            (30, match_mix),
            (40, match_mix),
        ],
        &[20, 30, 40],
    );
    let mut idx = SENTINEL;
    assert!(can_reuse_mix_texture(&mut fixture, 10, &mut idx));
    assert_eq!(idx, 1);
    let mut expected = key_events(10);
    expected.push(Event::Count);
    expected.extend(at_key_events(0, 20));
    expected.extend(at_key_events(1, 30));
    assert_eq!(fixture.events, expected);
}

#[test]
fn match_ignores_the_target_rendered_flag_and_requires_the_other_flag() {
    for target_rendered in [false, true] {
        for other_rendered in [false, true] {
            let target = MixFields::new(0xA000, -1, 1920, 1080, target_rendered);
            let other = MixFields::new(0xA000, -1, 1920, 1080, other_rendered);
            let mut fixture = Fixture::new(&[(10, target), (20, other)], &[20, 10]);
            let mut idx = SENTINEL;

            let matched = can_reuse_mix_texture(&mut fixture, 10, &mut idx);
            assert_eq!(matched, other_rendered);
            assert_eq!(idx, if other_rendered { 0 } else { SENTINEL });
            let mut expected = key_events(10);
            expected.push(Event::Count);
            expected.extend(at_key_events(0, 20));
            match other_rendered {
                true => {}
                false => expected.extend([Event::At { index: 1, mix: 10 }]),
            }
            assert_eq!(fixture.events, expected);
        }
    }
}

#[test]
fn every_key_field_must_match() {
    let target = MixFields::new(0xA000, -1, 1920, 1080, false);

    let cases = [
        (MixFields::new(0xB000, -1, 1920, 1080, true), false),
        (MixFields::new(0xA000, 0, 1920, 1080, true), false),
        (MixFields::new(0xA000, -1, 1921, 1080, true), false),
        (MixFields::new(0xA000, -1, 1920, 1081, true), false),
        (MixFields::new(0xA000, -1, 1920, 1080, false), false),
        (MixFields::new(0xA000, -1, 1920, 1080, true), true),
    ];
    for (other, matches) in cases {
        let mut fixture = Fixture::new(&[(10, target), (20, other)], &[20, 10]);
        let mut idx = SENTINEL;
        let matched = can_reuse_mix_texture(&mut fixture, 10, &mut idx);
        assert_eq!(matched, matches);
        assert_eq!(idx, if matches { 0 } else { SENTINEL });
        let mut expected = key_events(10);
        expected.push(Event::Count);
        expected.extend(at_key_events(0, 20));
        if !matches {
            expected.extend([Event::At { index: 1, mix: 10 }]);
        }
        assert_eq!(fixture.events, expected);
    }
}

#[test]
fn false_leaves_idx_untouched_and_true_writes_the_matching_position() {
    let target = MixFields::key(0xA000);
    let mut mismatch = MixFields::key(0xA000);
    mismatch.base_width += 1;

    for initial in [0usize, 1, 42, SENTINEL] {
        let mut fixture = Fixture::new(&[(10, target)], &[]);
        let mut idx = initial;
        assert!(!can_reuse_mix_texture(&mut fixture, 10, &mut idx));
        assert_eq!(idx, initial);

        let mut fixture = Fixture::new(&[(10, target), (20, mismatch)], &[20, 10]);
        let mut idx = initial;
        assert!(!can_reuse_mix_texture(&mut fixture, 10, &mut idx));
        assert_eq!(idx, initial);
    }

    let mut fixture = Fixture::new(&[(10, target), (20, mismatch), (30, target)], &[20, 30, 10]);
    let mut idx = 9;
    assert!(can_reuse_mix_texture(&mut fixture, 10, &mut idx));
    assert_eq!(idx, 1);
}

#[test]
fn mix_handles_are_forwarded_unchanged() {
    let target = MixFields::new(0x1234, 5, 640, 480, false);
    let mut other = target;
    other.rendered = true;
    let mut fixture = Fixture::new(&[(0xABC0, target), (0x77, other)], &[0x77, 0xABC0]);
    let mut idx = SENTINEL;

    assert!(can_reuse_mix_texture(&mut fixture, 0xABC0, &mut idx));
    assert_eq!(idx, 0);
    let mut expected = key_events(0xABC0);
    expected.push(Event::Count);
    expected.extend(at_key_events(0, 0x77));
    assert_eq!(fixture.events, expected);
}
