//! Tier 1 mirrors test_scene_destroy.c through the safe core. The model is a
//! set of scenes, each with an item list, two live mutexes and an allocation;
//! emptying a scene drops its items, and an item that is the last holder of a
//! nested scene or group destroys that one too (through the core again, as
//! `obs_source_destroy()` would). Every call is logged in order and checks
//! that the scene is still allocated and its mutexes still live. The real
//! items, mutexes and allocations stay Tier 2 and Tier 3.

use obs_scene::scene_destroy::{SceneDestroy, scene_destroy};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    RemoveAll(usize),
    VideoMutex(usize),
    AudioMutex(usize),
    Free(usize),
}
use Call::*;

#[derive(Clone, Debug, Default)]
struct SceneState {
    /// The scenes this scene's items hold last (nested scenes, groups).
    children: Vec<usize>,
    /// Its plain items.
    items: usize,
    emptied: bool,
    video_live: bool,
    audio_live: bool,
    allocated: bool,
}

#[derive(Default)]
struct Model {
    scenes: Vec<SceneState>,
    /// Plain items removed.
    removed_items: usize,
    log: Vec<Call>,
}

impl Model {
    /// `count` scenes, each with `items[i]` plain items, all live.
    fn new(items: &[usize]) -> Self {
        Self {
            scenes: items
                .iter()
                .map(|&items| SceneState {
                    items,
                    video_live: true,
                    audio_live: true,
                    allocated: true,
                    ..SceneState::default()
                })
                .collect(),
            ..Self::default()
        }
    }

    fn assert_allocated(&self, scene: usize, what: &str) {
        assert!(self.scenes[scene].allocated, "{what} after the free");
    }
}

impl SceneDestroy for Model {
    type Scene = usize;

    fn remove_all_items(&mut self, scene: usize) {
        self.assert_allocated(scene, "the item walk");
        let s = &self.scenes[scene];
        assert!(!s.emptied, "a scene is emptied once");
        assert!(
            s.video_live && s.audio_live,
            "the items go while both mutexes are live"
        );
        self.log.push(RemoveAll(scene));
        let s = &mut self.scenes[scene];
        s.emptied = true;
        self.removed_items += s.items;
        s.items = 0;
        // The children's last references go with the walk: each is
        // destroyed, through the same callback.
        for child in std::mem::take(&mut s.children) {
            scene_destroy(self, child);
        }
    }

    fn destroy_video_mutex(&mut self, scene: usize) {
        self.assert_allocated(scene, "the video mutex destroy");
        let s = &mut self.scenes[scene];
        assert!(s.emptied, "the video mutex goes after the items");
        assert!(s.video_live, "the video mutex is destroyed once");
        assert!(s.audio_live, "the video mutex goes before the audio mutex");
        s.video_live = false;
        self.log.push(VideoMutex(scene));
    }

    fn destroy_audio_mutex(&mut self, scene: usize) {
        self.assert_allocated(scene, "the audio mutex destroy");
        let s = &mut self.scenes[scene];
        assert!(!s.video_live, "the audio mutex goes after the video mutex");
        assert!(s.audio_live, "the audio mutex is destroyed once");
        s.audio_live = false;
        self.log.push(AudioMutex(scene));
    }

    fn free(&mut self, scene: usize) {
        self.assert_allocated(scene, "a second free");
        let s = &mut self.scenes[scene];
        assert!(
            s.emptied && !s.video_live && !s.audio_live,
            "the scene is freed last"
        );
        s.allocated = false;
        self.log.push(Free(scene));
    }
}

fn teardown(scene: usize) -> [Call; 4] {
    [
        RemoveAll(scene),
        VideoMutex(scene),
        AudioMutex(scene),
        Free(scene),
    ]
}

// destroy_scene_with_items: the items go, then the mutexes, then the scene.
#[test]
fn scene_with_items_is_emptied_then_freed() {
    let mut m = Model::new(&[3]);
    scene_destroy(&mut m, 0);
    assert_eq!(m.log, teardown(0));
    assert_eq!(m.removed_items, 3);
    assert!(!m.scenes[0].allocated);
}

// destroy_nested_scene: the inner scene is torn down inside the outer
// scene's walk, before the outer scene's mutexes go.
#[test]
fn nested_scene_goes_inside_the_walk() {
    let mut m = Model::new(&[2, 2]);
    m.scenes[0].children.push(1);
    scene_destroy(&mut m, 0);
    let mut expected = vec![RemoveAll(0)];
    expected.extend(teardown(1));
    expected.extend(&teardown(0)[1..]);
    assert_eq!(m.log, expected);
    assert_eq!(m.removed_items, 4);
    assert!(m.scenes.iter().all(|s| !s.allocated));
}

// destroy_group_with_items: a group's scene goes the same way.
#[test]
fn group_with_items_goes_inside_the_walk() {
    let mut m = Model::new(&[1, 2]);
    m.scenes[0].children.push(1);
    scene_destroy(&mut m, 0);
    assert_eq!(m.log[0], RemoveAll(0));
    assert_eq!(&m.log[1..5], &teardown(1));
    assert_eq!(&m.log[5..], &teardown(0)[1..]);
    assert_eq!(m.removed_items, 3);
}

// destroy_empty_group: an empty group is still emptied, then freed.
#[test]
fn empty_group_is_freed() {
    let mut m = Model::new(&[0, 0]);
    m.scenes[0].children.push(1);
    scene_destroy(&mut m, 0);
    assert_eq!(m.removed_items, 0);
    assert!(m.scenes.iter().all(|s| !s.allocated));
    assert_eq!(m.log.len(), 8);
}

// destroy_empty_scene: the same four calls with no items.
#[test]
fn empty_scene_runs_the_same_steps() {
    let mut m = Model::new(&[0]);
    scene_destroy(&mut m, 0);
    assert_eq!(m.log, teardown(0));
    assert_eq!(m.removed_items, 0);
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: obs_c_oracle::parity::cases(256), failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// Any tree of up to six scenes (each one's parent earlier) is torn down
    /// depth first: each scene's walk holds its children's whole teardowns,
    /// and every scene ends freed with its mutexes destroyed in order.
    #[test]
    fn any_tree_is_torn_down_depth_first(
        parents in proptest::collection::vec(0usize..6, 0..6),
        items in proptest::collection::vec(0usize..4, 7),
    ) {
        let count = parents.len() + 1;
        let mut m = Model::new(&items[..count]);
        for (i, &p) in parents.iter().enumerate() {
            let child = i + 1;
            m.scenes[p % child].children.push(child);
        }
        let children: Vec<Vec<usize>> = m.scenes.iter().map(|s| s.children.clone()).collect();
        scene_destroy(&mut m, 0);

        fn expect(scene: usize, children: &[Vec<usize>], out: &mut Vec<Call>) {
            out.push(RemoveAll(scene));
            for &child in &children[scene] {
                expect(child, children, out);
            }
            out.extend([VideoMutex(scene), AudioMutex(scene), Free(scene)]);
        }
        let mut expected = Vec::new();
        expect(0, &children, &mut expected);
        prop_assert_eq!(&m.log, &expected);
        prop_assert_eq!(m.removed_items, items[..count].iter().sum::<usize>());
        prop_assert!(m.scenes.iter().all(|s| !s.allocated && !s.video_live && !s.audio_live));
    }
}
