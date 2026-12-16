//! Tier 1: the registry teardown on a model registry, mirroring
//! test/cmocka/test_hotkeys_free.c.
use obs_hotkey::hotkeys_free::{Registry, free_all};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    RemoveHotkey(usize),
    Name(usize),
    Description(usize),
    Registerer(usize),
    FreeHotkey(usize),
    RemovePair(usize),
    FreePair(usize),
    Bindings,
    Translation(usize),
}

pub struct Model {
    /// Registered hotkey ids in hash order.
    pub hotkeys: Vec<usize>,
    /// Registered pair ids in hash order.
    pub pairs: Vec<usize>,
    pub bindings: usize,
    pub translations: Vec<bool>,
    /// Hotkeys taken out of the hash but not yet freed.
    pub detached: Vec<usize>,
    pub events: Vec<Event>,
}

impl Model {
    fn new(hotkeys: &[usize], pairs: &[usize], bindings: usize, keys: &[usize]) -> Self {
        let mut translations = vec![false; 16];
        for &key in keys {
            translations[key] = true;
        }
        Self {
            hotkeys: hotkeys.to_vec(),
            pairs: pairs.to_vec(),
            bindings,
            translations,
            detached: Vec::new(),
            events: Vec::new(),
        }
    }
}

impl Registry for Model {
    type Hotkey = usize;
    type Pair = usize;
    fn first_hotkey(&mut self) -> Option<usize> {
        self.hotkeys.first().copied()
    }
    fn remove_hotkey(&mut self, hotkey: usize) {
        self.hotkeys.retain(|&id| id != hotkey);
        self.detached.push(hotkey);
        self.events.push(Event::RemoveHotkey(hotkey));
    }
    fn free_name(&mut self, hotkey: usize) {
        assert!(self.detached.contains(&hotkey));
        self.events.push(Event::Name(hotkey));
    }
    fn free_description(&mut self, hotkey: usize) {
        assert!(self.detached.contains(&hotkey));
        self.events.push(Event::Description(hotkey));
    }
    fn release_registerer(&mut self, hotkey: usize) {
        assert!(self.detached.contains(&hotkey));
        self.events.push(Event::Registerer(hotkey));
    }
    fn free_hotkey(&mut self, hotkey: usize) {
        self.detached.retain(|&id| id != hotkey);
        self.events.push(Event::FreeHotkey(hotkey));
    }
    fn first_pair(&mut self) -> Option<usize> {
        self.pairs.first().copied()
    }
    fn remove_pair(&mut self, pair: usize) {
        self.pairs.retain(|&id| id != pair);
        self.events.push(Event::RemovePair(pair));
    }
    fn free_pair(&mut self, pair: usize) {
        self.events.push(Event::FreePair(pair));
    }
    fn free_bindings(&mut self) {
        self.bindings = 0;
        self.events.push(Event::Bindings);
    }
    fn translation_count(&self) -> usize {
        self.translations.len()
    }
    fn has_translation(&self, key: usize) -> bool {
        self.translations[key]
    }
    fn clear_translation(&mut self, key: usize) {
        assert!(self.translations[key]);
        self.translations[key] = false;
        self.events.push(Event::Translation(key));
    }
}

#[test]
fn frees_hotkeys_then_pairs_then_bindings_then_translations() {
    let mut model = Model::new(&[3, 1], &[0], 2, &[2, 9]);
    free_all(&mut model);
    assert_eq!(
        model.events,
        [
            Event::RemoveHotkey(3),
            Event::Name(3),
            Event::Description(3),
            Event::Registerer(3),
            Event::FreeHotkey(3),
            Event::RemoveHotkey(1),
            Event::Name(1),
            Event::Description(1),
            Event::Registerer(1),
            Event::FreeHotkey(1),
            Event::RemovePair(0),
            Event::FreePair(0),
            Event::Bindings,
            Event::Translation(2),
            Event::Translation(9),
        ]
    );
    assert!(model.hotkeys.is_empty());
    assert!(model.pairs.is_empty());
    assert!(model.detached.is_empty());
    assert_eq!(model.bindings, 0);
    assert!(model.translations.iter().all(|&set| !set));
}

#[test]
fn an_empty_registry_frees_only_the_bindings() {
    let mut model = Model::new(&[], &[], 0, &[]);
    free_all(&mut model);
    assert_eq!(model.events, [Event::Bindings]);
}

#[test]
fn a_second_free_does_nothing_more_than_the_bindings() {
    let mut model = Model::new(&[4], &[1, 2], 1, &[0, 15]);
    free_all(&mut model);
    model.events.clear();
    free_all(&mut model);
    assert_eq!(model.events, [Event::Bindings]);
}
