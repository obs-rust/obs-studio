//! Tier 1: the context hotkey release on a model registry, mirroring
//! test/cmocka/test_hotkey_context_release.c.
use obs_hotkey::context_release::{Registry, release, unregister_pair};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Lock(bool),
    Unlock,
    Unregister(usize),
    RemovePair(usize),
    FreePair(usize),
    FreeHotkeys,
    FreePairs,
    Data(bool),
}

#[derive(Default)]
pub struct Model {
    pub present: bool,
    pub locked: bool,
    pub next_pair_id: usize,
    /// Registered pairs: (pair id, first id, second id).
    pub pairs: Vec<(usize, usize, usize)>,
    pub hotkeys: Vec<usize>,
    pub context_pairs: Vec<usize>,
    pub hotkeys_freed: bool,
    pub pairs_freed: bool,
    pub data: bool,
    pub events: Vec<Event>,
}

impl Registry for Model {
    type Context = ();
    type Pair = usize;
    fn lock(&mut self) -> bool {
        assert!(!self.locked);
        self.events.push(Event::Lock(self.present));
        self.locked = self.present;
        self.present
    }
    fn unlock(&mut self) {
        assert!(self.locked);
        self.locked = false;
        self.events.push(Event::Unlock);
    }
    fn unregister(&mut self, id: usize) {
        self.events.push(Event::Unregister(id));
    }
    fn next_pair_id(&self) -> usize {
        self.next_pair_id
    }
    fn find_pair(&mut self, id: usize) -> Option<usize> {
        self.pairs.iter().position(|p| p.0 == id)
    }
    fn pair_member(&self, pair: usize, index: usize) -> usize {
        let (_, first, second) = self.pairs[pair];
        [first, second][index]
    }
    fn remove_pair(&mut self, pair: usize) {
        self.events.push(Event::RemovePair(self.pairs[pair].0));
    }
    fn free_pair(&mut self, pair: usize) {
        let (id, ..) = self.pairs.remove(pair);
        self.events.push(Event::FreePair(id));
    }
    fn hotkey_count(&self, (): ()) -> usize {
        self.hotkeys.len()
    }
    fn hotkey_at(&self, (): (), index: usize) -> usize {
        self.hotkeys[index]
    }
    fn free_hotkeys(&mut self, (): ()) {
        self.hotkeys.clear();
        self.hotkeys_freed = true;
        self.events.push(Event::FreeHotkeys);
    }
    fn pair_count(&self, (): ()) -> usize {
        self.context_pairs.len()
    }
    fn pair_at(&self, (): (), index: usize) -> usize {
        self.context_pairs[index]
    }
    fn free_pairs(&mut self, (): ()) {
        self.context_pairs.clear();
        self.pairs_freed = true;
        self.events.push(Event::FreePairs);
    }
    fn release_data(&mut self, (): ()) {
        self.events.push(Event::Data(self.data));
    }
}

fn source_context() -> Model {
    Model {
        present: true,
        next_pair_id: 1,
        pairs: vec![(0, 11, 12)],
        hotkeys: vec![10, 13],
        context_pairs: vec![0],
        data: true,
        ..Model::default()
    }
}

#[test]
fn source_context_unregisters_hotkeys_then_pairs() {
    let mut model = source_context();
    release(&mut model, ());
    use Event::*;
    assert_eq!(
        model.events,
        vec![
            Lock(true),
            Unregister(10),
            Unregister(13),
            FreeHotkeys,
            Unregister(11),
            Unregister(12),
            RemovePair(0),
            FreePair(0),
            FreePairs,
            Data(true),
            Unlock,
        ]
    );
    assert!(model.pairs.is_empty());
    assert!(model.hotkeys_freed && model.pairs_freed);
}

#[test]
fn removed_and_future_pairs_are_skipped() {
    let mut model = source_context();
    // Pair 0 already gone, pair 5 not yet handed out.
    model.pairs.clear();
    model.context_pairs = vec![0, 5];
    release(&mut model, ());
    use Event::*;
    assert_eq!(
        model.events,
        vec![
            Lock(true),
            Unregister(10),
            Unregister(13),
            FreeHotkeys,
            FreePairs,
            Data(true),
            Unlock,
        ]
    );
}

#[test]
fn future_pair_id_is_not_looked_up() {
    let mut model = source_context();
    model.next_pair_id = 0;
    unregister_pair(&mut model, 0);
    assert!(model.events.is_empty());
    assert_eq!(model.pairs.len(), 1);
}

#[test]
fn empty_context_only_frees() {
    let mut model = Model {
        present: true,
        ..Model::default()
    };
    release(&mut model, ());
    use Event::*;
    assert_eq!(
        model.events,
        vec![Lock(true), FreeHotkeys, FreePairs, Data(false), Unlock]
    );
}

#[test]
fn no_core_touches_nothing() {
    let mut absent = source_context();
    absent.present = false;
    release(&mut absent, ());
    assert_eq!(absent.events, vec![Event::Lock(false)]);
    assert!(!absent.hotkeys_freed && !absent.pairs_freed);
    assert_eq!(absent.hotkeys, vec![10, 13]);
}
