//! Tier 1: `obs_canvas_insert_source` / `obs_canvas_remove_source`
//! orchestration (#6604) over a recording host. Pins the call order of the
//! original, inside a reference on the canvas (#7702): the scene reference only
//! for a scene in a canvas that holds
//! scenes (`is_scene` asked only then), the previous canvas left first, the
//! weak reference released even when the canvas is gone (#2038), but never
//! while the source still points at it (#7743), the flags read after
//! `source_remove`, a group taken out of every scene of the old canvas, and
//! the canvas pointer always cleared. No scene is locked while the canvas's
//! list is (#7980).
use obs_core::canvas_source_list::{Host, Signal, insert_source, remove_source};

const SCENE_REF: u32 = 1 << 3;

/// Scenes are (scene source, item sources).
struct World {
    flags: [u32; 2],
    /// The source's weak canvas, by index.
    canvas_of: Vec<Option<usize>>,
    alive: [bool; 2],
    /// Not in its canvas's list, although it points at the canvas.
    unlisted: Vec<bool>,
    /// The source is still in the list of a canvas with no strong reference,
    /// and whether that canvas had a reference on it.
    dying: Option<bool>,
    /// The canvas gets no reference: its `canvas_destroy` handlers run.
    destroying: bool,
    /// Weak references this call holds.
    own_weak: usize,
    /// Another thread moves the source to this canvas in the signal.
    moved_in_signal: Option<usize>,
    scene_sources: Vec<usize>,
    groups: Vec<usize>,
    scenes: Vec<(usize, Vec<usize>)>,
    flip_flags_on_signal: bool,
    /// The canvas's source mutex is held, as during `enum_scenes`.
    list_locked: bool,
    calls: Vec<String>,
}

impl World {
    fn new(sources: usize) -> Self {
        Self {
            flags: [SCENE_REF, 0],
            canvas_of: vec![None; sources],
            alive: [true, true],
            unlisted: vec![false; sources],
            dying: None,
            destroying: false,
            own_weak: 0,
            moved_in_signal: None,
            scene_sources: Vec::new(),
            groups: Vec::new(),
            scenes: Vec::new(),
            flip_flags_on_signal: false,
            list_locked: false,
            calls: Vec::new(),
        }
    }
    fn log(&mut self, call: impl Into<String>) {
        self.calls.push(call.into());
    }
}

impl Host for World {
    type Canvas = usize;
    type Weak = Option<usize>;
    type Source = usize;
    type Scene = usize;
    type Item = (usize, usize);

    fn flags(&self, canvas: usize) -> u32 {
        self.flags[canvas]
    }
    fn is_scene(&mut self, source: usize) -> bool {
        self.log(format!("is_scene s{source}"));
        self.scene_sources.contains(&source)
    }
    fn get_ref(&mut self, source: usize) {
        self.log(format!("get_ref s{source}"));
    }
    fn has_canvas(&self, source: usize) -> bool {
        self.canvas_of[source].is_some()
    }
    fn set_weak(&mut self, source: usize, canvas: usize) {
        self.log(format!("set_weak s{source} c{canvas}"));
        self.canvas_of[source] = Some(canvas);
    }
    fn hold_canvas(&mut self, canvas: usize) -> Option<usize> {
        self.log(format!("hold_canvas c{canvas}"));
        (!self.destroying).then_some(canvas)
    }
    fn list(&mut self, canvas: usize, source: usize) {
        self.log(format!("list c{canvas} s{source}"));
    }
    fn signal(&mut self, signal: Signal, canvas: usize, source: usize) {
        self.log(format!("signal {signal:?} c{canvas} s{source}"));
        if self.flip_flags_on_signal {
            self.flags[canvas] ^= SCENE_REF;
        }
        if let Some(moved) = self.moved_in_signal.take() {
            self.canvas_of[source] = Some(moved);
        }
    }
    fn weak(&mut self, source: usize) -> Option<usize> {
        self.own_weak += 1;
        self.canvas_of[source]
    }
    fn canvas(&mut self, weak: Option<usize>) -> Option<usize> {
        assert!(self.own_weak > 0, "upgraded without a weak reference");
        let canvas = weak.filter(|&c| self.alive[c]);
        self.log(format!("canvas {weak:?} -> {canvas:?}"));
        canvas
    }
    fn release_weak(&mut self, _weak: Option<usize>) {
        self.own_weak -= 1;
    }
    fn unlist(&mut self, canvas: usize, source: usize) -> bool {
        self.log(format!("unlist c{canvas} s{source}"));
        !std::mem::replace(&mut self.unlisted[source], true)
    }
    fn leave_dying(&mut self, source: usize, weak: Option<usize>) -> bool {
        assert!(!weak.is_some_and(|c| self.alive[c]));
        let Some(held) = self.dying.take() else {
            return false;
        };
        self.log(format!("leave_dying s{source}"));
        held
    }
    fn release_source(&mut self, source: usize) {
        assert!(!self.list_locked, "a source released under the list's lock");
        self.log(format!("release_source s{source}"));
    }
    fn is_group(&mut self, source: usize) -> bool {
        self.log(format!("is_group s{source}"));
        self.groups.contains(&source)
    }
    fn enum_scenes<F: FnMut(&mut Self, usize)>(&mut self, canvas: usize, mut visit: F) {
        self.log(format!("enum_scenes c{canvas}"));
        let scenes: Vec<usize> = self.scenes.iter().map(|s| s.0).collect();
        self.list_locked = true;
        for scene in scenes {
            visit(self, scene);
        }
        self.list_locked = false;
    }
    fn scene(&mut self, source: usize) -> usize {
        self.log(format!("scene s{source}"));
        self.scenes.iter().position(|s| s.0 == source).unwrap()
    }
    fn enum_items<F: FnMut(&mut Self, (usize, usize))>(&mut self, scene: usize, mut visit: F) {
        assert!(!self.list_locked, "a scene locked under the list's lock");
        self.log(format!("enum_items {scene}"));
        for index in 0..self.scenes[scene].1.len() {
            visit(self, (scene, index));
        }
    }
    fn item_source(&self, item: (usize, usize)) -> usize {
        self.scenes[item.0].1[item.1]
    }
    fn remove_item(&mut self, item: (usize, usize)) {
        self.log(format!("remove_item {}/{}", item.0, item.1));
    }
    fn release_canvas(&mut self, canvas: usize) {
        self.log(format!("release_canvas c{canvas}"));
    }
    fn clear(&mut self, source: usize, weak: Option<usize>) {
        assert!(self.own_weak > 0, "compared with a released reference");
        if self.canvas_of[source] == weak {
            self.log(format!("clear s{source}"));
            self.canvas_of[source] = None;
        }
    }
}

#[test]
fn insert_scene_into_scene_holding_canvas_takes_a_reference() {
    let mut w = World::new(1);
    w.scene_sources.push(0);
    insert_source(&mut w, 0, 0);
    assert_eq!(
        w.calls,
        [
            "hold_canvas c0",
            "is_scene s0",
            "get_ref s0",
            "set_weak s0 c0",
            "list c0 s0",
            "signal Add c0 s0",
            "release_canvas c0"
        ]
    );
    assert_eq!(w.canvas_of[0], Some(0));
}

#[test]
fn insert_into_canvas_without_scene_refs_never_asks_is_scene() {
    let mut w = World::new(1);
    w.scene_sources.push(0);
    insert_source(&mut w, 1, 0);
    assert_eq!(
        w.calls,
        [
            "hold_canvas c1",
            "set_weak s0 c1",
            "list c1 s0",
            "signal Add c1 s0",
            "release_canvas c1"
        ]
    );
}

#[test]
fn insert_non_scene_takes_no_reference() {
    let mut w = World::new(1);
    insert_source(&mut w, 0, 0);
    assert_eq!(
        w.calls,
        [
            "hold_canvas c0",
            "is_scene s0",
            "set_weak s0 c0",
            "list c0 s0",
            "signal Add c0 s0",
            "release_canvas c0"
        ]
    );
}

#[test]
fn insert_leaves_the_previous_canvas_first() {
    let mut w = World::new(1);
    w.scene_sources.push(0);
    w.canvas_of[0] = Some(1);
    insert_source(&mut w, 0, 0);
    assert_eq!(
        w.calls,
        [
            "hold_canvas c0",
            "is_scene s0",
            "get_ref s0",
            "canvas Some(1) -> Some(1)",
            "unlist c1 s0",
            "signal Remove c1 s0",
            "is_group s0",
            "release_canvas c1",
            "clear s0",
            "set_weak s0 c0",
            "list c0 s0",
            "signal Add c0 s0",
            "release_canvas c0"
        ]
    );
    assert_eq!(w.canvas_of[0], Some(0));
}

#[test]
fn insert_with_a_dead_previous_canvas_still_releases_the_weak_reference() {
    let mut w = World::new(1);
    w.canvas_of[0] = Some(1);
    w.alive[1] = false;
    insert_source(&mut w, 1, 0);
    assert_eq!(
        w.calls,
        [
            "hold_canvas c1",
            "canvas Some(1) -> None",
            "clear s0",
            "set_weak s0 c1",
            "list c1 s0",
            "signal Add c1 s0",
            "release_canvas c1"
        ]
    );
}

#[test]
fn remove_with_no_canvas_only_releases_and_clears() {
    let mut w = World::new(1);
    remove_source(&mut w, 0);
    assert_eq!(w.calls, ["canvas None -> None", "clear s0"]);

    let mut w = World::new(1);
    w.canvas_of[0] = Some(0);
    w.alive[0] = false;
    remove_source(&mut w, 0);
    assert_eq!(w.calls, ["canvas Some(0) -> None", "clear s0"]);
    assert_eq!(w.canvas_of[0], None);
}

#[test]
fn remove_releases_a_scene_held_by_the_canvas() {
    let mut w = World::new(1);
    w.scene_sources.push(0);
    w.canvas_of[0] = Some(0);
    remove_source(&mut w, 0);
    assert_eq!(
        w.calls,
        [
            "canvas Some(0) -> Some(0)",
            "unlist c0 s0",
            "signal Remove c0 s0",
            "is_scene s0",
            "release_source s0",
            "is_group s0",
            "release_canvas c0",
            "clear s0"
        ]
    );
}

#[test]
fn remove_reads_the_flags_after_the_signal() {
    // The source_remove callback turns SCENE_REF on for canvas 1.
    let mut w = World::new(1);
    w.scene_sources.push(0);
    w.canvas_of[0] = Some(1);
    w.flip_flags_on_signal = true;
    remove_source(&mut w, 0);
    assert!(w.calls.contains(&"release_source s0".to_string()));

    // And off for canvas 0.
    let mut w = World::new(1);
    w.scene_sources.push(0);
    w.canvas_of[0] = Some(0);
    w.flip_flags_on_signal = true;
    remove_source(&mut w, 0);
    assert!(!w.calls.iter().any(|c| c.starts_with("is_scene")));
    assert!(!w.calls.iter().any(|c| c.starts_with("release_source")));
}

/// #7980: the canvas's scenes are referenced under its lock and walked after
/// it, so a scene's lock is never taken inside the canvas's.
#[test]
fn remove_takes_a_group_out_of_every_scene_of_the_canvas() {
    // Sources: 0 the group, 1, 2 and 4 scenes, 3 another source.
    let mut w = World::new(5);
    w.groups.push(0);
    w.canvas_of[0] = Some(1);
    w.scenes = vec![(1, vec![3, 0, 0]), (2, vec![]), (4, vec![0])];
    remove_source(&mut w, 0);
    assert_eq!(
        w.calls,
        [
            "canvas Some(1) -> Some(1)",
            "unlist c1 s0",
            "signal Remove c1 s0",
            "is_group s0",
            "enum_scenes c1",
            "get_ref s1",
            "get_ref s2",
            "get_ref s4",
            "scene s1",
            "enum_items 0",
            "remove_item 0/1",
            "remove_item 0/2",
            "release_source s1",
            "scene s2",
            "enum_items 1",
            "release_source s2",
            "scene s4",
            "enum_items 2",
            "remove_item 2/0",
            "release_source s4",
            "release_canvas c1",
            "clear s0"
        ]
    );
}

/// #7742: another thread took the source out of the list first. It signals and
/// drops the canvas's reference; this call must not do it again.
#[test]
fn remove_of_a_source_that_left_the_list_does_nothing_more() {
    let mut w = World::new(1);
    w.scene_sources.push(0);
    w.groups.push(0);
    w.canvas_of[0] = Some(0);
    w.unlisted[0] = true;
    remove_source(&mut w, 0);
    assert_eq!(
        w.calls,
        [
            "canvas Some(0) -> Some(0)",
            "unlist c0 s0",
            "release_canvas c0",
            "clear s0"
        ]
    );
    assert_eq!(w.own_weak, 0);
}

/// #7743: a canvas the source got in the meantime stays.
#[test]
fn remove_clears_only_the_canvas_it_removed_the_source_from() {
    let mut w = World::new(1);
    w.canvas_of[0] = Some(0);
    w.moved_in_signal = Some(1);
    remove_source(&mut w, 0);
    assert_eq!(w.canvas_of[0], Some(1));
    assert_eq!(w.own_weak, 0);
}

/// #7744: the canvas's last strong reference is gone, but its destroy has not
/// reached the list yet.
#[test]
fn remove_leaves_the_list_of_a_dying_canvas() {
    for held in [false, true] {
        let mut w = World::new(1);
        w.canvas_of[0] = Some(0);
        w.alive[0] = false;
        w.dying = Some(held);
        remove_source(&mut w, 0);
        let mut expected = vec!["canvas Some(0) -> None", "leave_dying s0"];
        if held {
            expected.push("release_source s0");
        }
        expected.push("clear s0");
        assert_eq!(w.calls, expected, "held: {held}");
        assert_eq!(w.own_weak, 0);
    }
}

/// A `canvas_destroy` handler inserts in the canvas that is being destroyed,
/// which gives no reference.
#[test]
fn insert_in_a_canvas_that_is_destroyed_releases_nothing() {
    let mut w = World::new(1);
    w.destroying = true;
    insert_source(&mut w, 1, 0);
    assert_eq!(
        w.calls,
        [
            "hold_canvas c1",
            "set_weak s0 c1",
            "list c1 s0",
            "signal Add c1 s0"
        ]
    );
}
