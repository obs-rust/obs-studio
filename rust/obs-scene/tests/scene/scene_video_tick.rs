//! Tier 1 mirrors test_scene_video_tick.c through the safe core. The model
//! is a set of scenes (an item list, a video and an audio lock, the active
//! flag of the scene's source) and items (a texrender that is rendered or
//! reset, a queue of audio actions and the applied visibility). Every lock,
//! read and call is logged in order, the locks are checked to be held where
//! the C holds them, and a hook can change a scene's list when a lock is
//! taken, as another thread could between the two walks. The real locks,
//! texrenders and actions stay Tier 2 and Tier 3.

use obs_scene::scene_video_tick::{VideoTick, video_tick};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    VideoLock(usize),
    VideoUnlock(usize),
    AudioLock(usize),
    AudioUnlock(usize),
    First(usize),
    Next(usize),
    HasTex(usize),
    Reset(usize),
    Active(usize),
    Apply(usize),
}

#[derive(Clone, Debug, Default)]
struct Scene {
    items: Vec<usize>,
    active: bool,
    video_locked: bool,
    audio_locked: bool,
    /// The list the scene gets when its audio lock is taken.
    on_audio_lock: Option<Vec<usize>>,
}

#[derive(Clone, Debug, Default)]
struct Item {
    scene: usize,
    texrender: Option<bool>,
    actions: Vec<bool>,
    visible: bool,
}

#[derive(Default)]
struct Model {
    scenes: Vec<Scene>,
    items: Vec<Item>,
    log: Vec<Call>,
}

impl Model {
    fn scene(&mut self, active: bool) -> usize {
        self.scenes.push(Scene {
            active,
            ..Scene::default()
        });
        self.scenes.len() - 1
    }

    /// An item at the end of `scene`, with a rendered texrender or none.
    fn item(&mut self, scene: usize, texrender: bool) -> usize {
        self.items.push(Item {
            scene,
            texrender: texrender.then_some(true),
            actions: Vec::new(),
            visible: true,
        });
        let item = self.items.len() - 1;
        self.scenes[scene].items.push(item);
        item
    }

    fn locked(&self, item: usize) -> (bool, bool) {
        let scene = &self.scenes[self.items[item].scene];
        (scene.video_locked, scene.audio_locked)
    }

    fn any_lock(&self) -> bool {
        self.scenes.iter().any(|s| s.video_locked || s.audio_locked)
    }

    /// The scene whose list holds `item` now (a hook may have moved it).
    fn list_of(&self, item: usize) -> &Vec<usize> {
        self.scenes
            .iter()
            .map(|s| &s.items)
            .find(|items| items.contains(&item))
            .expect("the item is in a list")
    }
}

impl VideoTick for Model {
    type Scene = usize;
    type Item = usize;

    fn video_lock(&mut self, scene: usize) {
        assert!(!self.scenes[scene].video_locked, "video lock taken twice");
        assert!(
            !self.scenes[scene].audio_locked,
            "video lock under the audio lock"
        );
        self.scenes[scene].video_locked = true;
        self.log.push(Call::VideoLock(scene));
    }

    fn video_unlock(&mut self, scene: usize) {
        assert!(
            self.scenes[scene].video_locked,
            "video unlock without the lock"
        );
        self.scenes[scene].video_locked = false;
        self.log.push(Call::VideoUnlock(scene));
    }

    fn audio_lock(&mut self, scene: usize) {
        assert!(!self.scenes[scene].audio_locked, "audio lock taken twice");
        assert!(!self.scenes[scene].video_locked, "both locks held");
        self.scenes[scene].audio_locked = true;
        if let Some(items) = self.scenes[scene].on_audio_lock.take() {
            self.scenes[scene].items = items;
        }
        self.log.push(Call::AudioLock(scene));
    }

    fn audio_unlock(&mut self, scene: usize) {
        assert!(
            self.scenes[scene].audio_locked,
            "audio unlock without the lock"
        );
        self.scenes[scene].audio_locked = false;
        self.log.push(Call::AudioUnlock(scene));
    }

    fn first_item(&mut self, scene: usize) -> Option<usize> {
        let s = &self.scenes[scene];
        assert!(s.video_locked || s.audio_locked, "list read with no lock");
        self.log.push(Call::First(scene));
        s.items.first().copied()
    }

    fn next(&mut self, item: usize) -> Option<usize> {
        let (video, audio) = self.locked(item);
        assert!(video || audio, "list read with no lock");
        self.log.push(Call::Next(item));
        let list = self.list_of(item);
        let at = list.iter().position(|&i| i == item).unwrap();
        list.get(at + 1).copied()
    }

    fn has_texrender(&mut self, item: usize) -> bool {
        assert_eq!(
            self.locked(item),
            (true, false),
            "texrender read outside the video lock"
        );
        self.log.push(Call::HasTex(item));
        self.items[item].texrender.is_some()
    }

    fn reset_texrender(&mut self, item: usize) {
        assert_eq!(
            self.locked(item),
            (true, false),
            "texrender reset outside the video lock"
        );
        self.log.push(Call::Reset(item));
        let texrender = self.items[item]
            .texrender
            .as_mut()
            .expect("reset of no texrender");
        *texrender = false;
    }

    fn source_active(&mut self, scene: usize) -> bool {
        assert!(!self.any_lock(), "obs_source_active() under a scene lock");
        self.log.push(Call::Active(scene));
        self.scenes[scene].active
    }

    fn apply_audio_actions(&mut self, item: usize) {
        assert_eq!(
            self.locked(item),
            (false, true),
            "actions applied outside the audio lock"
        );
        self.log.push(Call::Apply(item));
        let it = &mut self.items[item];
        for visible in it.actions.drain(..) {
            it.visible = visible;
        }
    }
}

fn tick(m: &mut Model, scene: usize) {
    m.log.clear();
    video_tick(m, scene);
    assert!(!m.any_lock(), "a lock left held");
}

use Call::*;

/// An inactive scene: the texrenders reset under the video lock, then every
/// item's actions apply under the audio lock, each walk from the first item.
#[test]
fn inactive_resets_then_applies() {
    let mut m = Model::default();
    let s = m.scene(false);
    let a = m.item(s, true);
    let b = m.item(s, false);
    let c = m.item(s, true);
    tick(&mut m, s);
    assert_eq!(
        m.log,
        [
            VideoLock(s),
            First(s),
            HasTex(a),
            Reset(a),
            Next(a),
            HasTex(b),
            Next(b),
            HasTex(c),
            Reset(c),
            Next(c),
            VideoUnlock(s),
            Active(s),
            AudioLock(s),
            First(s),
            Apply(a),
            Next(a),
            Apply(b),
            Next(b),
            Apply(c),
            Next(c),
            AudioUnlock(s),
        ]
    );
}

/// An active scene: only the texrenders reset; the actions wait for the
/// audio thread.
#[test]
fn active_only_resets() {
    let mut m = Model::default();
    let s = m.scene(true);
    let a = m.item(s, false);
    let b = m.item(s, true);
    m.items[a].actions = vec![false];
    tick(&mut m, s);
    assert_eq!(
        m.log,
        [
            VideoLock(s),
            First(s),
            HasTex(a),
            Next(a),
            HasTex(b),
            Reset(b),
            Next(b),
            VideoUnlock(s),
            Active(s),
        ]
    );
    assert_eq!(m.items[a].actions, [false]);
    assert!(m.items[a].visible);
}

#[test]
fn empty_scene() {
    let mut m = Model::default();
    let s = m.scene(false);
    tick(&mut m, s);
    assert_eq!(
        m.log,
        [
            VideoLock(s),
            First(s),
            VideoUnlock(s),
            Active(s),
            AudioLock(s),
            First(s),
            AudioUnlock(s),
        ]
    );
    m.scenes[s].active = true;
    tick(&mut m, s);
    assert_eq!(m.log, [VideoLock(s), First(s), VideoUnlock(s), Active(s)]);
}

/// test_scene_video_tick.c inactive_applies: a queued hide applies on the
/// tick; a show and a hide queued together apply in order.
#[test]
fn inactive_applies_queued_actions() {
    let mut m = Model::default();
    let s = m.scene(false);
    let a = m.item(s, false);
    m.items[a].actions = vec![false];
    tick(&mut m, s);
    assert!(!m.items[a].visible);
    assert!(m.items[a].actions.is_empty());

    m.items[a].actions = vec![true, false];
    tick(&mut m, s);
    assert!(!m.items[a].visible);
    m.items[a].actions = vec![true];
    tick(&mut m, s);
    assert!(m.items[a].visible);
    assert!(m.items[a].actions.is_empty());
}

/// test_scene_video_tick.c active_waits: queued actions stay queued tick
/// after tick while the scene is active, and apply on the first tick after.
#[test]
fn active_waits_then_applies() {
    let mut m = Model::default();
    let s = m.scene(true);
    let a = m.item(s, false);
    m.items[a].actions = vec![false, true];
    for _ in 0..3 {
        tick(&mut m, s);
        assert_eq!(m.items[a].actions, [false, true]);
        assert!(m.items[a].visible);
    }
    m.scenes[s].active = false;
    tick(&mut m, s);
    assert!(m.items[a].actions.is_empty());
    assert!(m.items[a].visible);
    assert!(m.log.contains(&Apply(a)));
}

/// test_scene_video_tick.c texrender_resets: each tick resets a rendered
/// texrender; an item without one never gets one.
#[test]
fn texrender_resets_every_tick() {
    let mut m = Model::default();
    for active in [false, true] {
        let s = m.scene(active);
        let plain = m.item(s, false);
        let tex = m.item(s, true);
        for _ in 0..3 {
            m.items[tex].texrender = Some(true);
            tick(&mut m, s);
            assert_eq!(m.items[tex].texrender, Some(false));
            assert_eq!(m.items[plain].texrender, None);
            assert_eq!(m.log.iter().filter(|c| matches!(c, Reset(_))).count(), 1);
        }
    }
}

/// A group is an item of its parent scene: the parent's tick resets the
/// group item's texrender and applies its actions, and leaves the group's
/// own items to the group scene's tick.
#[test]
fn group_items_left_to_the_group_tick() {
    let mut m = Model::default();
    let s = m.scene(false);
    let g = m.scene(false);
    let group_item = m.item(s, true);
    let child = m.item(g, true);
    m.items[child].actions = vec![false];
    tick(&mut m, s);
    assert!(
        !m.log
            .iter()
            .any(|c| matches!(c, HasTex(i) | Reset(i) | Apply(i) if *i == child))
    );
    assert_eq!(m.items[child].texrender, Some(true));
    assert_eq!(m.items[child].actions, [false]);
    assert!(m.log.contains(&Reset(group_item)));
    assert!(m.log.contains(&Apply(group_item)));

    tick(&mut m, g);
    assert_eq!(m.items[child].texrender, Some(false));
    assert!(m.items[child].actions.is_empty());
    assert!(!m.items[child].visible);
}

/// The second walk reads the list afresh under the audio lock: an item added
/// between the two locks gets its actions applied, a removed one does not.
#[test]
fn second_walk_rereads_the_list() {
    let mut m = Model::default();
    let s = m.scene(false);
    let a = m.item(s, false);
    let b = m.item(s, true);
    let other = m.scene(false);
    let late = m.item(other, false);
    m.scenes[other].items.clear();
    m.items[late].scene = s;
    m.scenes[s].on_audio_lock = Some(vec![late, b]);
    tick(&mut m, s);
    assert_eq!(
        m.log,
        [
            VideoLock(s),
            First(s),
            HasTex(a),
            Next(a),
            HasTex(b),
            Reset(b),
            Next(b),
            VideoUnlock(s),
            Active(s),
            AudioLock(s),
            First(s),
            Apply(late),
            Next(late),
            Apply(b),
            Next(b),
            AudioUnlock(s),
        ]
    );
}

/// The tick takes no other scene's lock and touches no other scene's items.
#[test]
fn other_scenes_untouched() {
    let mut m = Model::default();
    let s = m.scene(false);
    let other = m.scene(false);
    let x = m.item(other, true);
    m.items[x].actions = vec![false];
    let a = m.item(s, true);
    tick(&mut m, s);
    assert!(m.log.iter().all(|c| !matches!(
        c,
        VideoLock(o) | AudioLock(o) | First(o) | Active(o) if *o == other
    )));
    assert_eq!(m.items[x].texrender, Some(true));
    assert_eq!(m.items[x].actions, [false]);
    assert_eq!(m.items[a].texrender, Some(false));
}
