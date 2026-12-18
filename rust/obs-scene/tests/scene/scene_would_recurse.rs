//! Tier 1 mirrors test_scene_would_recurse.c (and the recursion cases of
//! test_sceneitem_group_add_remove.c and test_scene_reorder_items2.c)
//! through the safe core. The model is a set of sources, each with its
//! children in order (a scene's items, hidden ones included), scenes that
//! own a source and items that show one. Every read and walk is logged in
//! order. The real scenes and the real `obs_source_enum_full_tree()` stay
//! Tier 2 and Tier 3.

use obs_scene::scene_would_recurse::{WouldRecurse, would_recurse};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    ItemSource(usize),
    SceneSource(usize),
    Walk(usize),
    Child(usize),
}
use Call::*;

#[derive(Clone, Debug, Default)]
struct Model {
    /// Each source's children, in walk order.
    children: Vec<Vec<usize>>,
    /// The source each scene owns.
    scene_source: Vec<usize>,
    /// The source each item shows.
    item_source: Vec<usize>,
    calls: Vec<Call>,
}

impl Model {
    /// The full tree of `root`, depth first, like
    /// `obs_source_enum_full_tree()` (every child, then its own children).
    fn walk(&self, root: usize, out: &mut Vec<usize>) {
        for &child in &self.children[root] {
            self.walk(child, out);
            out.push(child);
        }
    }
}

impl WouldRecurse for Model {
    type Scene = usize;
    type Item = usize;
    type Source = usize;

    fn item_source(&mut self, item: usize) -> usize {
        self.calls.push(ItemSource(item));
        self.item_source[item]
    }

    fn scene_source(&mut self, scene: usize) -> usize {
        self.calls.push(SceneSource(scene));
        self.scene_source[scene]
    }

    fn enum_full_tree(&mut self, root: usize, child: &mut dyn FnMut(usize)) {
        self.calls.push(Walk(root));
        let mut order = Vec::new();
        self.walk(root, &mut order);
        for c in order {
            self.calls.push(Child(c));
            child(c);
        }
    }
}

/// Sources 0 A, 1 B, 2 C, 3 D, 4 E, 5 G (the group's scene), 6 an input.
/// A holds G, C holds A, B holds C, G and D, D holds E, E holds the input.
/// Scenes 0..=5 own sources 0..=5. Items: 0 C in B, 1 G in B, 2 D in B,
/// 3 the input in E.
fn fixture() -> Model {
    Model {
        children: vec![
            vec![5],
            vec![2, 5, 3],
            vec![0],
            vec![4],
            vec![6],
            vec![],
            vec![],
        ],
        scene_source: vec![0, 1, 2, 3, 4, 5],
        item_source: vec![2, 5, 3, 6],
        calls: Vec::new(),
    }
}

const G: usize = 5;

#[test]
fn two_levels_up_refused() {
    let mut m = fixture();
    assert!(would_recurse(&mut m, G, 0));
}

#[test]
fn unrelated_nested_scene_moves() {
    let mut m = fixture();
    assert!(!would_recurse(&mut m, G, 2));
    let mut m = fixture();
    assert!(!would_recurse(&mut m, G, 3));
}

#[test]
fn the_group_itself_refused_without_a_walk() {
    let mut m = fixture();
    assert!(would_recurse(&mut m, G, 1));
    assert!(
        !m.calls.iter().any(|c| matches!(c, Walk(_))),
        "{:?}",
        m.calls
    );
}

#[test]
fn a_scene_directly_holding_the_group_refused() {
    let mut m = fixture();
    m.item_source.push(0);
    assert!(would_recurse(&mut m, G, 4));
}

/// The original reads both sources, then walks the item's source to the
/// end even after a match.
#[test]
fn walks_the_whole_tree() {
    let mut m = fixture();
    // B holds C (which leads to G) and then D and E: the walk goes on past G.
    m.item_source.push(1);
    assert!(would_recurse(&mut m, G, 4));
    let walked: Vec<usize> = m
        .calls
        .iter()
        .filter_map(|c| match c {
            Child(s) => Some(*s),
            _ => None,
        })
        .collect();
    assert_eq!(walked, vec![5, 0, 2, 5, 6, 4, 3]);
    assert_eq!(m.calls.first(), Some(&ItemSource(4)));
    assert!(m.calls.contains(&SceneSource(G)));
    assert!(m.calls.contains(&Walk(1)));
}

/// The answer is whether the scene's source is the item's own or in its tree.
fn expected(m: &Model, to: usize, item: usize) -> bool {
    let target = m.scene_source[to];
    let root = m.item_source[item];
    let mut tree = Vec::new();
    m.walk(root, &mut tree);
    root == target || tree.contains(&target)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]
    /// Random forests (a source only holds later sources, so there is no
    /// cycle): the answer matches the definition.
    #[test]
    fn random_trees_match_the_definition(
        edges in proptest::collection::vec((0usize..6, 1usize..6, any::<bool>()), 0..12),
        to in 0usize..6,
        item_source in 0usize..6,
    ) {
        let mut children = vec![Vec::new(); 6];
        for (parent, offset, keep) in edges {
            let child = parent + offset;
            if keep && child < 6 {
                children[parent].push(child);
            }
        }
        let mut m = Model {
            children,
            scene_source: (0..6).collect(),
            item_source: vec![item_source],
            calls: Vec::new(),
        };
        let want = expected(&m, to, 0);
        prop_assert_eq!(would_recurse(&mut m, to, 0), want);
    }
}
