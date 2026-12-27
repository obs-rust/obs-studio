//! Tier 1: assertions from test_canvas_move_scene.c, using safe host identities.
use obs_core::canvas_move::{Host, move_scene};

#[derive(Debug, PartialEq)]
struct Event(usize, usize, bool);

struct Model {
    owners: [Option<usize>; 5],
    items: [Vec<usize>; 2],
    group_items: Vec<usize>,
    events: Vec<Event>,
    scene_refs: [bool; 2],
    /// Set while `enumerate_items` runs: the moved scene is locked.
    locked: bool,
    /// Membership changes made while the scene was locked (#8021).
    changed_while_locked: usize,
    refs: [usize; 5],
    /// Sources whose reference cannot be taken (being destroyed).
    dying: Vec<usize>,
}

impl Model {
    fn new(scene_refs: [bool; 2]) -> Self {
        Self {
            owners: [Some(0); 5],
            items: [vec![], vec![]],
            group_items: vec![],
            events: vec![],
            scene_refs,
            locked: false,
            changed_while_locked: 0,
            refs: [0; 5],
            dying: vec![],
        }
    }
    fn find(&self, canvas: usize, source: usize) -> Option<usize> {
        (self.owners[source] == Some(canvas)).then_some(source)
    }
}

impl Host for Model {
    type Handle = usize;
    fn scene_source(&self, scene: usize) -> usize {
        scene
    }
    fn item_source(&self, item: usize) -> usize {
        item
    }
    fn is_group(&self, source: usize) -> bool {
        source >= 3
    }
    fn get_ref(&mut self, source: usize) -> Option<usize> {
        if self.dying.contains(&source) {
            return None;
        }
        self.refs[source] += 1;
        Some(source)
    }
    fn release(&mut self, source: usize) {
        assert!(
            self.refs[source] > 0,
            "released a reference it did not take"
        );
        self.refs[source] -= 1;
    }
    fn remove_source(&mut self, source: usize) {
        self.changed_while_locked += usize::from(self.locked);
        if let Some(owner) = self.owners[source].take() {
            self.events.push(Event(source, owner, false));
            // Existing remove_source detaches shared group items from scenes
            // still on the old canvas, including a same-canvas moved scene.
            for scene in 0..2 {
                if self.owners[scene] == Some(owner) {
                    self.items[scene].retain(|&item| item != source);
                }
            }
        }
    }
    fn insert_source(&mut self, canvas: usize, source: usize) {
        self.changed_while_locked += usize::from(self.locked);
        self.owners[source] = Some(canvas);
        self.events.push(Event(source, canvas, true));
    }
    fn enumerate_items<F: FnMut(&mut Self, usize)>(&mut self, scene: usize, mut visit: F) {
        // The existing enumerator retains each item, so removing its source
        // during the callback must not invalidate this visit.
        self.locked = true;
        for item in self.items[scene].clone() {
            if self.items[scene].contains(&item) {
                visit(self, item);
            }
        }
        self.locked = false;
    }
}

#[test]
fn empty_scene_move() {
    for flags in [[false, true], [true, false]] {
        let mut host = Model::new(flags);
        assert_eq!(host.scene_refs, flags);
        move_scene(&mut host, 0, 1);
        assert_eq!(host.owners[0], Some(1));
        assert_eq!(host.find(0, 0), None);
        assert_eq!(host.find(1, 0), Some(0));
        assert_eq!(host.items[0].len(), 0);
        move_scene(&mut host, 0, 0);
        assert_eq!(host.owners[0], Some(0));
        assert_eq!(host.find(1, 0), None);
    }
}

fn migrate_groups(same_canvas: bool) {
    let dst = usize::from(!same_canvas);
    let mut host = Model::new([false; 2]);
    // Scene 0, observer 1, ordinary child 2, groups 3 and 4.
    // Deliberately reverse creation order, with the ordinary source between.
    host.items = [vec![4, 2, 3], vec![3, 4]];
    host.group_items = vec![2];
    move_scene(&mut host, 0, dst);
    assert_eq!(host.events.len(), 6);
    for (i, source) in [0, 4, 3].into_iter().enumerate() {
        assert_eq!(host.events[2 * i], Event(source, 0, false));
        assert_eq!(host.events[2 * i + 1], Event(source, dst, true));
        assert_eq!(host.owners[source], Some(dst));
    }
    assert_eq!(host.owners[2], Some(0));
    assert_eq!(host.owners[1], Some(0));
    assert_eq!(host.items[0].len(), if same_canvas { 1 } else { 3 });
    assert_eq!(host.group_items.len(), 1);
    assert_eq!(host.group_items[0], 2);
    assert!(host.items[1].is_empty());
    for source in [3, 4] {
        assert_eq!(host.items[0].contains(&source), !same_canvas);
        if !same_canvas {
            assert_eq!(host.find(0, source), None);
        }
    }
    assert_eq!(host.find(dst, 3), Some(3));
}

#[test]
fn group_migration_order() {
    migrate_groups(false);
}

#[test]
fn same_canvas_migration() {
    migrate_groups(true);
}

#[test]
fn groups_move_after_the_scene_is_unlocked() {
    // #8021: leaving a canvas locks that canvas's scenes, so no group may
    // leave while the moved scene is locked by its enumeration.
    for same_canvas in [false, true] {
        let mut host = Model::new([false; 2]);
        host.items = [vec![4, 2, 3], vec![3, 4]];
        move_scene(&mut host, 0, usize::from(!same_canvas));
        assert_eq!(host.changed_while_locked, 0);
        assert_eq!(host.events.len(), 6);
        assert_eq!(
            host.refs, [0; 5],
            "every reference taken for the move is released"
        );
    }
}

#[test]
fn a_group_being_destroyed_is_not_moved() {
    let mut host = Model::new([false; 2]);
    host.items = [vec![4, 2, 3], vec![]];
    host.dying = vec![4];
    move_scene(&mut host, 0, 1);
    assert_eq!(
        host.events,
        [
            Event(0, 0, false),
            Event(0, 1, true),
            Event(3, 0, false),
            Event(3, 1, true)
        ]
    );
    assert_eq!(host.owners[4], Some(0));
    assert_eq!(host.refs, [0; 5]);
}
