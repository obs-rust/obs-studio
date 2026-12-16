//! Tier 1: binding removal on a model bindings array, mirroring
//! test/cmocka/test_hotkey_binding_removal.c (#6516).
use obs_hotkey::remove_bindings::{Bindings, remove_bindings};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Binding {
    pub id: usize,
    pub pressed: bool,
    /// Tells bindings apart when ids repeat.
    pub tag: usize,
}

#[derive(Default)]
pub struct Model {
    pub bindings: Vec<Binding>,
    /// Tags of the bindings released, in order.
    pub released: Vec<usize>,
    /// Bindings the first release callback adds (a callback that loads
    /// bindings), at the front so every index moves.
    pub on_release: Vec<Binding>,
}

impl Model {
    pub fn new(bindings: &[(usize, bool)]) -> Self {
        Self {
            bindings: bindings
                .iter()
                .enumerate()
                .map(|(tag, &(id, pressed))| Binding { id, pressed, tag })
                .collect(),
            ..Self::default()
        }
    }
}

impl Bindings for Model {
    fn count(&self) -> usize {
        self.bindings.len()
    }
    fn hotkey_id(&self, index: usize) -> usize {
        self.bindings[index].id
    }
    fn pressed(&self, index: usize) -> bool {
        self.bindings[index].pressed
    }
    fn release(&mut self, index: usize) {
        assert!(
            self.bindings[index].pressed,
            "released an unpressed binding"
        );
        self.bindings[index].pressed = false;
        self.released.push(self.bindings[index].tag);
        let added = std::mem::take(&mut self.on_release);
        for (n, b) in added.into_iter().enumerate() {
            self.bindings.insert(n, b);
        }
    }
    fn move_binding(&mut self, from: usize, to: usize) {
        assert!(to < from && from < self.bindings.len());
        self.bindings[to] = self.bindings[from];
    }
    fn truncate(&mut self, len: usize) {
        assert!(len <= self.bindings.len());
        self.bindings.truncate(len);
    }
}

fn ids(model: &Model) -> Vec<(usize, usize)> {
    model.bindings.iter().map(|b| (b.id, b.tag)).collect()
}

#[test]
fn removes_only_the_id_and_keeps_order() {
    let mut m = Model::new(&[(1, false), (2, false), (1, false), (3, false), (1, false)]);
    assert!(remove_bindings(&mut m, 1));
    assert_eq!(ids(&m), vec![(2, 1), (3, 3)]);
    assert!(m.released.is_empty());
}

#[test]
fn no_binding_of_the_id_returns_false_and_changes_nothing() {
    let mut m = Model::new(&[(2, true), (3, false)]);
    assert!(!remove_bindings(&mut m, 1));
    assert_eq!(ids(&m), vec![(2, 0), (3, 1)]);
    assert!(
        m.bindings[0].pressed,
        "another id's pressed binding stays pressed"
    );
    assert!(m.released.is_empty());

    let mut empty = Model::new(&[]);
    assert!(!remove_bindings(&mut empty, 0));
}

#[test]
fn each_pressed_binding_is_released_once_before_removal() {
    let mut m = Model::new(&[(1, true), (2, true), (1, false), (1, true)]);
    assert!(remove_bindings(&mut m, 1));
    assert_eq!(m.released, vec![0, 3]);
    assert_eq!(ids(&m), vec![(2, 1)]);
    assert!(m.bindings[0].pressed);
}

#[test]
fn survives_a_release_callback_that_loads_bindings() {
    let mut m = Model::new(&[(5, false), (1, true), (1, true)]);
    m.on_release = vec![
        Binding {
            id: 1,
            pressed: true,
            tag: 10,
        },
        Binding {
            id: 7,
            pressed: false,
            tag: 11,
        },
    ];
    assert!(remove_bindings(&mut m, 1));
    // The first release (tag 1) loads a pressed binding of 1 (tag 10) at the
    // front; the rescan releases it, then tag 2.
    assert_eq!(m.released, vec![1, 10, 2]);
    assert_eq!(ids(&m), vec![(7, 11), (5, 0)]);
}
