//! Tier 1: `obs_source_get_width()` and `obs_source_get_height()` on a model
//! of what the core reaches: sources with data or not, a type, filters, a
//! base width and height each, the `filter_mutex` lock and unlock and the
//! walks over the filters, recorded in call order. The Tier 2 cmocka tests that reach these exports
//! (test_source_size_filter_walk, test_filter_size_no_target, test_async_rotation_normalize,
//! test_group_empty_bounds, ...) cover the real C.
use core::ffi::CStr;
use obs_source::get_size::{Axis, HEIGHT_FUNCTION, Libobs, QUERIES, SOURCE, WIDTH_FUNCTION, get};
use obs_source::size_route::{TYPE_FILTER, TYPE_TRANSITION};
use std::collections::VecDeque;

const INPUT: i32 = 0;
const SCENE: i32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    Log(&'static CStr),
    Lock(usize),
    Unlock(usize),
    Begin(usize),
    End(usize),
    Base(usize, Axis),
}

#[derive(Clone)]
struct Node {
    data: bool,
    kind: i32,
    filters: Vec<usize>,
    size: [u32; 2],
}

struct Model {
    nodes: Vec<Node>,
    events: Vec<Event>,
    locked: Vec<usize>,
    walking: bool,
    /// What the list becomes during each query, in order.
    changes: VecDeque<Vec<usize>>,
}

impl Model {
    fn new(nodes: Vec<Node>) -> Self {
        Self {
            nodes,
            events: Vec::new(),
            locked: Vec::new(),
            walking: false,
            changes: VecDeque::new(),
        }
    }
}

fn node(kind: i32, filters: &[usize], size: [u32; 2]) -> Node {
    Node {
        data: true,
        kind,
        filters: filters.to_vec(),
        size,
    }
}

impl Libobs for Model {
    type Source = usize;
    type Walk = usize;

    fn log_null(&mut self, function: &'static CStr) {
        self.events.push(Event::Log(function));
    }
    fn has_data(&mut self, source: usize) -> bool {
        self.nodes[source].data
    }
    fn source_type(&mut self, source: usize) -> i32 {
        self.nodes[source].kind
    }
    fn lock_filters(&mut self, source: usize) {
        assert!(!self.locked.contains(&source), "locked twice");
        self.locked.push(source);
        self.events.push(Event::Lock(source));
    }
    fn unlock_filters(&mut self, source: usize) {
        assert_eq!(self.locked.pop(), Some(source), "unlocked out of order");
        self.events.push(Event::Unlock(source));
    }
    fn filter_count(&mut self, source: usize) -> usize {
        assert!(self.locked.contains(&source), "filters read unlocked");
        self.nodes[source].filters.len()
    }
    fn filter(&mut self, source: usize, index: usize) -> Option<usize> {
        assert!(self.locked.contains(&source), "filters read unlocked");
        Some(self.nodes[source].filters[index])
    }
    fn begin_walk(&mut self, source: usize) -> usize {
        assert!(self.locked.contains(&source), "walk begun unlocked");
        self.walking = true;
        self.events.push(Event::Begin(source));
        source
    }
    fn end_walk(&mut self, source: usize, walk: usize) -> bool {
        assert_eq!(walk, source);
        assert!(self.locked.is_empty(), "walk ended under a lock");
        self.walking = false;
        self.events.push(Event::End(source));
        let Some(filters) = self.changes.pop_front() else {
            return false;
        };
        self.nodes[source].filters = filters;
        true
    }
    fn base_size(&mut self, source: usize, axis: Axis) -> u32 {
        assert!(self.locked.is_empty(), "the plugin is asked under a lock");
        self.events.push(Event::Base(source, axis));
        self.nodes[source].size[match axis {
            Axis::Width => 0,
            Axis::Height => 1,
        }]
    }
}

const AXES: [Axis; 2] = [Axis::Width, Axis::Height];

#[test]
fn axis_names_the_call() {
    assert_eq!(Axis::Width.function(), WIDTH_FUNCTION);
    assert_eq!(Axis::Height.function(), HEIGHT_FUNCTION);
    assert_eq!(WIDTH_FUNCTION, c"obs_source_get_width");
    assert_eq!(HEIGHT_FUNCTION, c"obs_source_get_height");
    assert_eq!(SOURCE, c"source");
}

#[test]
fn null_source_logs_its_function_and_answers_zero() {
    for axis in AXES {
        let mut m = Model::new(vec![]);
        assert_eq!(get(&mut m, None, axis), 0);
        assert_eq!(m.events, [Event::Log(axis.function())]);
    }
}

#[test]
fn no_data_answers_zero_silently() {
    for kind in [INPUT, TYPE_FILTER, TYPE_TRANSITION, SCENE] {
        for axis in AXES {
            let mut n = node(kind, &[1], [7, 9]);
            n.data = false;
            let mut m = Model::new(vec![n, node(TYPE_FILTER, &[], [1, 2])]);
            assert_eq!(get(&mut m, Some(0), axis), 0);
            assert!(m.events.is_empty(), "{:?}", m.events);
        }
    }
}

#[test]
fn filter_answers_its_own_base_without_a_lock() {
    for axis in AXES {
        // A filter's own filter list is never read.
        let mut m = Model::new(vec![
            node(TYPE_FILTER, &[1], [640, 360]),
            node(TYPE_FILTER, &[], [1, 2]),
        ]);
        let want = if axis == Axis::Width { 640 } else { 360 };
        assert_eq!(get(&mut m, Some(0), axis), want);
        assert_eq!(m.events, [Event::Base(0, axis)]);
    }
}

#[test]
fn unfiltered_source_answers_its_base_after_the_unlock() {
    for kind in [INPUT, TYPE_TRANSITION, SCENE, 4, -1] {
        for axis in AXES {
            let mut m = Model::new(vec![node(kind, &[], [1920, 1080])]);
            let want = if axis == Axis::Width { 1920 } else { 1080 };
            assert_eq!(get(&mut m, Some(0), axis), want);
            assert_eq!(
                m.events,
                [Event::Lock(0), Event::Unlock(0), Event::Base(0, axis)]
            );
            assert!(m.locked.is_empty());
        }
    }
}

#[test]
fn filtered_source_starts_at_its_first_filter() {
    for kind in [INPUT, TYPE_TRANSITION, SCENE] {
        for axis in AXES {
            let mut m = Model::new(vec![
                node(kind, &[2, 1], [1920, 1080]),
                node(TYPE_FILTER, &[], [11, 12]),
                node(TYPE_FILTER, &[], [1280, 720]),
            ]);
            let want = if axis == Axis::Width { 1280 } else { 720 };
            assert_eq!(get(&mut m, Some(0), axis), want);
            assert_eq!(m.events, query(2, axis));
        }
    }
}

#[test]
fn zero_base_size_passes_through() {
    for axis in AXES {
        let mut m = Model::new(vec![node(INPUT, &[], [0, 0])]);
        assert_eq!(get(&mut m, Some(0), axis), 0);
        assert_eq!(
            m.events,
            [Event::Lock(0), Event::Unlock(0), Event::Base(0, axis)]
        );
    }
}

/// A query of node 0 that asks the filter `node`.
fn query(node: usize, axis: Axis) -> [Event; 5] {
    [
        Event::Lock(0),
        Event::Begin(0),
        Event::Unlock(0),
        Event::Base(node, axis),
        Event::End(0),
    ]
}

/// Node 0 with the filters 1 and 2, whose list becomes each of `changes`
/// during a query.
fn changing(filters: &[usize], changes: &[&[usize]]) -> Model {
    let mut m = Model::new(vec![
        node(INPUT, filters, [100, 200]),
        node(TYPE_FILTER, &[], [101, 201]),
        node(TYPE_FILTER, &[], [102, 202]),
    ]);
    m.changes = changes.iter().map(|list| list.to_vec()).collect();
    m
}

#[test]
fn a_changed_list_is_asked_again() {
    let mut m = changing(&[1, 2], &[&[2]]);
    assert_eq!(get(&mut m, Some(0), Axis::Width), 102);
    assert_eq!(
        m.events,
        [query(1, Axis::Width), query(2, Axis::Width)].concat()
    );
}

#[test]
fn the_source_answers_when_the_last_filter_left() {
    let mut m = changing(&[1], &[&[]]);
    assert_eq!(get(&mut m, Some(0), Axis::Height), 200);
    let mut want = query(1, Axis::Height).to_vec();
    want.extend([
        Event::Lock(0),
        Event::Unlock(0),
        Event::Base(0, Axis::Height),
    ]);
    assert_eq!(m.events, want);
    assert!(!m.walking);
}

#[test]
fn a_list_that_always_changes_is_asked_without_the_last_filter() {
    let always: Vec<&[usize]> = vec![&[1, 2]; QUERIES + 3];
    let mut m = changing(&[1, 2], &always);
    assert_eq!(get(&mut m, Some(0), Axis::Width), 102);
    let mut want = query(1, Axis::Width).repeat(QUERIES);
    want.extend(query(2, Axis::Width));
    assert_eq!(m.events, want);

    let always: Vec<&[usize]> = vec![&[1]; QUERIES + 3];
    let mut m = changing(&[1], &always);
    assert_eq!(get(&mut m, Some(0), Axis::Width), 100);
    assert!(!m.walking && m.locked.is_empty());
}

#[test]
fn every_u32_passes_through() {
    for size in [1, 0x7fff_ffff, 0x8000_0000, u32::MAX] {
        let mut m = Model::new(vec![node(INPUT, &[], [size, size ^ 1])]);
        assert_eq!(get(&mut m, Some(0), Axis::Width), size);
        assert_eq!(get(&mut m, Some(0), Axis::Height), size ^ 1);
    }
}
