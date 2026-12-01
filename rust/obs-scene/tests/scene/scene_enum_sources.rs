//! Tier 1 mirrors test_scene_enum_sources.c through the safe core. The model
//! is a scene's item list, each item's show and hide transitions, active
//! flag and source, the running transitions, the items' references, the
//! scene's lock depth and a callback script that can change any of them.
//! The real scenes, mutexes and references stay Tier 2 and Tier 3.
use obs_scene::scene_enum_sources::{Walk, enum_sources};
use std::collections::{BTreeMap, BTreeSet};

/// Items are 1..; their sources 100 + item; transitions 200...
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Lock,
    Unlock,
    First,
    Next(u32),
    Addref(u32),
    Release(u32),
    Show(u32),
    Hide(u32),
    Running(Option<u32>),
    Active(u32),
    Source(u32),
    Visit(Option<u32>),
}

#[derive(Clone, Copy, Debug, Default)]
struct Item {
    show: Option<u32>,
    hide: Option<u32>,
    active: bool,
}

/// What the callback saw: the child, the lock depth and every item's
/// references.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Seen {
    child: Option<u32>,
    depth: i32,
    refs: BTreeMap<u32, i32>,
}

#[derive(Default)]
struct State {
    list: Vec<u32>,
    items: BTreeMap<u32, Item>,
    running: BTreeSet<u32>,
    refs: BTreeMap<u32, i32>,
    depth: i32,
    calls: Vec<Call>,
    seen: Vec<Seen>,
}

impl State {
    fn with(count: u32) -> Self {
        let list: Vec<u32> = (1..=count).collect();
        Self {
            items: list
                .iter()
                .map(|&item| {
                    (
                        item,
                        Item {
                            active: true,
                            ..Item::default()
                        },
                    )
                })
                .collect(),
            refs: list.iter().map(|&item| (item, 1)).collect(),
            list,
            ..Self::default()
        }
    }

    fn item(&mut self, item: u32) -> &mut Item {
        self.items.get_mut(&item).expect("a known item")
    }

    /// obs_sceneitem_remove(): unlinked, the scene's reference dropped.
    fn remove(&mut self, item: u32) {
        self.list.retain(|&i| i != item);
        *self.refs.entry(item).or_default() -= 1;
    }

    fn children(&self) -> Vec<Option<u32>> {
        self.seen.iter().map(|s| s.child).collect()
    }
}

type Script = Box<dyn FnMut(&mut State, usize, Option<u32>)>;

struct Model {
    state: State,
    script: Script,
}

impl Model {
    fn new(state: State) -> Self {
        Self {
            state,
            script: Box::new(|_, _, _| {}),
        }
    }

    fn scripted(
        state: State,
        script: impl FnMut(&mut State, usize, Option<u32>) + 'static,
    ) -> Self {
        Self {
            state,
            script: Box::new(script),
        }
    }

    fn run(mut self, active: bool) -> State {
        enum_sources(&mut self, active);
        self.state
    }
}

fn src(item: u32) -> u32 {
    100 + item
}

impl Walk for Model {
    type Item = u32;
    type Source = u32;

    fn lock(&mut self) {
        self.state.calls.push(Call::Lock);
        self.state.depth += 1;
    }

    fn unlock(&mut self) {
        self.state.calls.push(Call::Unlock);
        self.state.depth -= 1;
    }

    fn first(&mut self) -> Option<u32> {
        self.state.calls.push(Call::First);
        self.state.list.first().copied()
    }

    fn next(&mut self, item: u32) -> Option<u32> {
        self.state.calls.push(Call::Next(item));
        let list = &self.state.list;
        let at = list
            .iter()
            .position(|&i| i == item)
            .expect("next of an item outside the scene's list");
        list.get(at + 1).copied()
    }

    fn addref(&mut self, item: u32) {
        self.state.calls.push(Call::Addref(item));
        *self.state.refs.entry(item).or_default() += 1;
    }

    fn release(&mut self, item: u32) {
        self.state.calls.push(Call::Release(item));
        *self.state.refs.entry(item).or_default() -= 1;
    }

    fn show_transition(&mut self, item: u32) -> Option<u32> {
        self.state.calls.push(Call::Show(item));
        self.state.item(item).show
    }

    fn hide_transition(&mut self, item: u32) -> Option<u32> {
        self.state.calls.push(Call::Hide(item));
        self.state.item(item).hide
    }

    fn running(&mut self, transition: Option<u32>) -> bool {
        self.state.calls.push(Call::Running(transition));
        transition.is_some_and(|t| self.state.running.contains(&t))
    }

    fn active(&mut self, item: u32) -> bool {
        self.state.calls.push(Call::Active(item));
        self.state.item(item).active
    }

    fn source(&mut self, item: u32) -> Option<u32> {
        self.state.calls.push(Call::Source(item));
        Some(src(item))
    }

    fn visit(&mut self, child: Option<u32>) {
        self.state.calls.push(Call::Visit(child));
        let index = self.state.seen.len();
        self.state.seen.push(Seen {
            child,
            depth: self.state.depth,
            refs: self.state.refs.clone(),
        });
        (self.script)(&mut self.state, index, child);
    }
}

#[test]
fn empty_scene_calls_nothing() {
    for active in [true, false] {
        let state = Model::new(State::with(0)).run(active);
        assert_eq!(state.calls, [Call::Lock, Call::First, Call::Unlock]);
        assert!(state.seen.is_empty());
    }
}

#[test]
fn walks_items_in_order_holding_each() {
    for active in [true, false] {
        let state = Model::new(State::with(3)).run(active);
        assert_eq!(state.children(), [Some(src(1)), Some(src(2)), Some(src(3))]);
        for (i, seen) in state.seen.iter().enumerate() {
            assert_eq!(seen.depth, 1);
            for (&item, &refs) in &seen.refs {
                let current = usize::try_from(item).unwrap() == i + 1;
                assert_eq!(refs, if current { 2 } else { 1 });
            }
        }
        assert_eq!(state.depth, 0);
        assert!(state.refs.values().all(|&r| r == 1));
    }
}

#[test]
fn active_walk_skips_inactive_items() {
    let mut state = State::with(3);
    state.item(2).active = false;
    let active = Model::new(state).run(true);
    assert_eq!(active.children(), [Some(src(1)), Some(src(3))]);

    let mut state = State::with(3);
    state.item(2).active = false;
    let all = Model::new(state).run(false);
    assert_eq!(all.children(), [Some(src(1)), Some(src(2)), Some(src(3))]);
}

/// Item 1 with show 201 and hide 202, item 2 plain.
fn with_transitions(running: &[u32], active: bool) -> State {
    let mut state = State::with(2);
    *state.item(1) = Item {
        show: Some(201),
        hide: Some(202),
        active,
    };
    state.running = running.iter().copied().collect();
    state
}

#[test]
fn active_walk_reports_running_transition() {
    let run = |running: &[u32], active: bool| {
        Model::new(with_transitions(running, active))
            .run(true)
            .children()
    };
    assert_eq!(run(&[], true), [Some(src(1)), Some(src(2))]);
    assert_eq!(run(&[201], true), [Some(201), Some(src(1)), Some(src(2))]);
    assert_eq!(
        run(&[201, 202], true),
        [Some(201), Some(src(1)), Some(src(2))]
    );
    assert_eq!(run(&[202], true), [Some(202), Some(src(1)), Some(src(2))]);
    assert_eq!(run(&[202], false), [Some(202), Some(src(2))]);
    assert_eq!(run(&[201], false), [Some(201), Some(src(2))]);
    assert_eq!(run(&[], false), [Some(src(2))]);
}

#[test]
fn all_walk_reports_every_transition() {
    for running in [&[][..], &[201, 202][..]] {
        for active in [true, false] {
            let state = Model::new(with_transitions(running, active)).run(false);
            assert_eq!(
                state.children(),
                [Some(201), Some(202), Some(src(1)), Some(src(2))]
            );
        }
    }
    let mut state = State::with(2);
    state.item(1).hide = Some(202);
    state.item(2).show = Some(201);
    let state = Model::new(state).run(false);
    assert_eq!(
        state.children(),
        [Some(202), Some(src(1)), Some(201), Some(src(2))]
    );
}

#[test]
fn removing_current_item_continues() {
    for active in [true, false] {
        let state = Model::scripted(State::with(3), |state, _, child| {
            if child == Some(src(2)) {
                state.remove(2);
            }
        })
        .run(active);
        assert_eq!(state.children(), [Some(src(1)), Some(src(2)), Some(src(3))]);
        assert_eq!(state.seen[1].refs[&2], 2);
        assert_eq!(state.seen[2].refs[&2], 0);
        assert_eq!(state.refs[&2], 0);
        assert_eq!(state.list, [1, 3]);
    }
}

/// The next item is read before the callbacks: one appended by a callback
/// after the last item is not walked, one inserted after the current one is
/// not either.
#[test]
fn next_is_read_before_the_callbacks() {
    for active in [true, false] {
        let mut state = State::with(2);
        state.items.insert(
            3,
            Item {
                active: true,
                ..Item::default()
            },
        );
        let state = Model::scripted(state, |state, index, _| {
            if index == 1 {
                state.list.push(3);
                state.refs.insert(3, 1);
            }
        })
        .run(active);
        assert_eq!(state.children(), [Some(src(1)), Some(src(2))]);
        assert_eq!(state.list, [1, 2, 3]);
    }
}

/// Fields read after a callback see what it changed: the active flag after
/// the transition's visit, the hide transition after the show's.
#[test]
fn fields_are_read_after_earlier_callbacks() {
    let state = Model::scripted(with_transitions(&[201], true), |state, _, child| {
        if child == Some(201) {
            state.item(1).active = false;
        }
    })
    .run(true);
    assert_eq!(state.children(), [Some(201), Some(src(2))]);

    let state = Model::scripted(with_transitions(&[], true), |state, _, child| {
        if child == Some(201) {
            state.item(1).hide = None;
        }
    })
    .run(false);
    assert_eq!(state.children(), [Some(201), Some(src(1)), Some(src(2))]);
}

#[test]
fn active_walk_call_order() {
    let mut state = with_transitions(&[202], true);
    state.item(2).active = false;
    let state = Model::new(state).run(true);
    assert_eq!(
        state.calls,
        [
            Call::Lock,
            Call::First,
            Call::Next(1),
            Call::Addref(1),
            Call::Show(1),
            Call::Running(Some(201)),
            Call::Hide(1),
            Call::Running(Some(202)),
            Call::Visit(Some(202)),
            Call::Active(1),
            Call::Source(1),
            Call::Visit(Some(src(1))),
            Call::Release(1),
            Call::Next(2),
            Call::Addref(2),
            Call::Show(2),
            Call::Running(None),
            Call::Hide(2),
            Call::Running(None),
            Call::Active(2),
            Call::Release(2),
            Call::Unlock,
        ]
    );

    // A running show transition: the hide transition is not asked for.
    let state = Model::new(with_transitions(&[201, 202], true)).run(true);
    assert_eq!(
        state.calls[..9],
        [
            Call::Lock,
            Call::First,
            Call::Next(1),
            Call::Addref(1),
            Call::Show(1),
            Call::Running(Some(201)),
            Call::Visit(Some(201)),
            Call::Active(1),
            Call::Source(1),
        ]
    );
}

#[test]
fn all_walk_call_order() {
    let state = Model::new(with_transitions(&[201], false)).run(false);
    assert_eq!(
        state.calls,
        [
            Call::Lock,
            Call::First,
            Call::Next(1),
            Call::Addref(1),
            Call::Show(1),
            Call::Visit(Some(201)),
            Call::Hide(1),
            Call::Visit(Some(202)),
            Call::Source(1),
            Call::Visit(Some(src(1))),
            Call::Release(1),
            Call::Next(2),
            Call::Addref(2),
            Call::Show(2),
            Call::Hide(2),
            Call::Source(2),
            Call::Visit(Some(src(2))),
            Call::Release(2),
            Call::Unlock,
        ]
    );
}
