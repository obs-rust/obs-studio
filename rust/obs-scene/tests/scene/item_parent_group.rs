//! Tier 1 for `obs-scene::item_parent_group` (#7222): the group-of-item walk
//! of `get_sceneitem_parent_group()` on a model scene. `linked_first_matching_parent_group`
//! ports the walk assertions of `test_sceneitem_get_group.c` (the case of the
//! same name) 1:1; the rest pin the reads the walk makes.
use obs_scene::item_parent_group::{ParentGroup, parent_group};
use proptest::prelude::*;

/// A scene id; `None` stands for NULL.
type Scene = Option<u8>;

#[derive(Clone, Debug, Default)]
struct Item {
    is_group: bool,
    /// The source's `context.data`; `None` for a NULL source, which the walk
    /// must never read.
    sub: Option<Scene>,
    parent: Scene,
    next: Option<usize>,
}

#[derive(Debug, PartialEq, Eq)]
enum Read {
    IsGroup(usize),
    First,
    Next(usize),
    Sub(usize),
    Parent(usize),
}

#[derive(Debug, Default)]
struct Model {
    items: Vec<Item>,
    first: Option<usize>,
    reads: Vec<Read>,
}

impl ParentGroup for Model {
    type Item = usize;
    type Scene = Scene;

    fn is_group(&mut self, item: usize) -> bool {
        self.reads.push(Read::IsGroup(item));
        self.items[item].is_group
    }

    fn first_item(&mut self) -> Option<usize> {
        self.reads.push(Read::First);
        self.first
    }

    fn next(&mut self, item: usize) -> Option<usize> {
        self.reads.push(Read::Next(item));
        self.items[item].next
    }

    fn sub_scene(&mut self, group: usize) -> Scene {
        self.reads.push(Read::Sub(group));
        self.items[group]
            .sub
            .expect("the walk reads only a group's source")
    }

    fn parent(&mut self, item: usize) -> Scene {
        self.reads.push(Read::Parent(item));
        self.items[item].parent
    }
}

/// The fixture of `test_sceneitem_get_group.c`: `items[0..5]` linked in
/// order (not yet the scene's), then `child` at index 5, whose parent is
/// `scenes[1]`.
const CHILD: usize = 5;

fn fixture() -> Model {
    let mut items: Vec<Item> = (0..5)
        .map(|i| Item {
            next: (i + 1 < 5).then_some(i + 1),
            ..Item::default()
        })
        .collect();
    items.push(Item {
        parent: Some(1),
        ..Item::default()
    });
    Model {
        items,
        ..Model::default()
    }
}

fn query(m: &mut Model) -> Option<usize> {
    m.reads.clear();
    parent_group(m, CHILD)
}

#[test]
fn linked_first_matching_parent_group() {
    let mut m = fixture();
    assert_eq!(query(&mut m), None, "empty scene");
    m.first = Some(0);
    assert_eq!(
        query(&mut m),
        None,
        "non-groups need no source, even with matching parent"
    );
    m.items[0].parent = m.items[CHILD].parent;
    for item in &mut m.items[1..=3] {
        item.is_group = true;
    }
    m.items[1].sub = Some(Some(2));
    m.items[2].sub = m.items[CHILD].parent.into();
    m.items[3].sub = m.items[CHILD].parent.into();
    assert_eq!(
        query(&mut m),
        Some(2),
        "skip ordinary item and foreign group"
    );
    // items[2].removed = true: the model has no removed flag to consult.
    assert_eq!(query(&mut m), Some(2), "removed flag is not consulted");
    m.items[2].sub = Some(Some(2));
    assert_eq!(query(&mut m), Some(3));
    m.items[CHILD].parent = Some(0);
    assert_eq!(query(&mut m), None, "no matching group / foreign child");
    m.items[CHILD].parent = None;
    assert_eq!(query(&mut m), None);
    m.items[1].sub = Some(None);
    assert_eq!(query(&mut m), Some(1), "NULL parent matches NULL context");
}

#[test]
fn group_item_has_no_parent_group_and_reads_nothing_else() {
    let mut m = fixture();
    m.first = Some(0);
    m.items[CHILD].is_group = true;
    m.items[0].is_group = true;
    m.items[0].sub = Some(Some(1));
    assert_eq!(query(&mut m), None);
    assert_eq!(m.reads, [Read::IsGroup(CHILD)]);
}

#[test]
fn walk_reads_in_the_original_order() {
    let mut m = fixture();
    m.first = Some(0);
    m.items[1].is_group = true;
    m.items[1].sub = Some(Some(9));
    m.items[2].is_group = true;
    m.items[2].sub = Some(Some(1));
    assert_eq!(query(&mut m), Some(2));
    // The item's group flag, the first item, then per item its flag and,
    // for a group, its sub-scene and the item's parent (read again each
    // time), then the link to the next one. Nothing after the match.
    assert_eq!(
        m.reads,
        [
            Read::IsGroup(CHILD),
            Read::First,
            Read::IsGroup(0),
            Read::Next(0),
            Read::IsGroup(1),
            Read::Sub(1),
            Read::Parent(CHILD),
            Read::Next(1),
            Read::IsGroup(2),
            Read::Sub(2),
            Read::Parent(CHILD),
        ]
    );
}

#[test]
fn no_match_walks_to_the_end() {
    let mut m = fixture();
    m.first = Some(3);
    assert_eq!(query(&mut m), None);
    assert_eq!(
        m.reads,
        [
            Read::IsGroup(CHILD),
            Read::First,
            Read::IsGroup(3),
            Read::Next(3),
            Read::IsGroup(4),
            Read::Next(4),
        ]
    );
}

fn arb_model() -> impl Strategy<Value = (Model, usize)> {
    (
        prop::collection::vec(
            (
                any::<bool>(),
                prop::option::of(0..3u8),
                prop::option::of(0..3u8),
            ),
            1..8,
        ),
        any::<prop::sample::Index>(),
        any::<prop::sample::Index>(),
        any::<bool>(),
    )
        .prop_map(|(raw, first, target, empty)| {
            let n = raw.len();
            let items = raw
                .into_iter()
                .enumerate()
                .map(|(i, (is_group, sub, parent))| Item {
                    is_group,
                    sub: is_group.then_some(sub),
                    parent,
                    next: (i + 1 < n).then_some(i + 1),
                })
                .collect();
            let first = (!empty).then(|| first.index(n));
            (
                Model {
                    items,
                    first,
                    reads: Vec::new(),
                },
                target.index(n),
            )
        })
}

proptest! {
    #[test]
    fn matches_the_first_group_of_the_parent((mut m, target) in arb_model()) {
        let expected = if m.items[target].is_group {
            None
        } else {
            let parent = m.items[target].parent;
            let mut cur = m.first;
            let mut found = None;
            while let Some(i) = cur {
                if m.items[i].is_group && m.items[i].sub == Some(parent) {
                    found = Some(i);
                    break;
                }
                cur = m.items[i].next;
            }
            found
        };
        prop_assert_eq!(parent_group(&mut m, target), expected);
        // Only groups' sources are read (the model panics otherwise), and
        // nothing is read after the match.
        if let Some(found) = expected {
            prop_assert_eq!(m.reads.last(), Some(&Read::Parent(target)));
            prop_assert!(m.reads.contains(&Read::Sub(found)));
        }
    }
}
