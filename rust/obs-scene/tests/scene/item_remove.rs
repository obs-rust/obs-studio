//! Tier 1 mirrors test_sceneitem_remove.c through the safe core. The model is
//! one item (its removed flag, parent, references and destroy) in a scene
//! (its item list, `"item_remove"` signals and the two mutexes); the real
//! scenes, locks and signals stay Tier 2 and Tier 3.
use obs_scene::item_remove::{Remove, remove};
use std::cell::{Cell, RefCell};

/// Model scenes: 0 is NULL.
const NULL: u32 = 0;
const SCENE: u32 = 1;
const GROUP: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Removed,
    Parent,
    Lock(u32),
    RemoveInternal,
    Unlock(u32),
    Release,
}

/// What `"item_remove"` or the destroy saw: the scene, whether the item was
/// marked removed, and the mutexes another thread could take (video, audio).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Seen {
    scene: u32,
    removed: bool,
    free: (bool, bool),
}

#[derive(Debug)]
struct Model {
    removed: Cell<bool>,
    parent: Cell<u32>,
    refs: Cell<u32>,
    listed: Cell<bool>,
    /// Lock depth of each scene's video and audio mutex, by scene.
    video: RefCell<[u32; 3]>,
    audio: RefCell<[u32; 3]>,
    signals: RefCell<Vec<Seen>>,
    destroyed: RefCell<Option<Seen>>,
    calls: RefCell<Vec<Call>>,
}

impl Model {
    fn new(parent: u32, refs: u32) -> Self {
        Self {
            removed: Cell::new(false),
            parent: Cell::new(parent),
            refs: Cell::new(refs),
            listed: Cell::new(true),
            video: RefCell::default(),
            audio: RefCell::default(),
            signals: RefCell::default(),
            destroyed: RefCell::default(),
            calls: RefCell::default(),
        }
    }

    fn log(&self, call: Call) {
        self.calls.borrow_mut().push(call);
    }

    fn free(&self, scene: u32) -> (bool, bool) {
        let index = scene as usize;
        (
            self.video.borrow()[index] == 0,
            self.audio.borrow()[index] == 0,
        )
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.borrow().clone()
    }
}

impl Remove for Model {
    type Scene = u32;

    fn removed(&self) -> bool {
        self.log(Call::Removed);
        self.removed.get()
    }

    fn parent(&self) -> u32 {
        self.log(Call::Parent);
        self.parent.get()
    }

    fn lock(&self, scene: u32) {
        self.log(Call::Lock(scene));
        let index = scene as usize;
        self.video.borrow_mut()[index] += 1;
        assert!(self.video.borrow()[index] > 0);
        self.audio.borrow_mut()[index] += 1;
    }

    /// Detaching clears the item's parent, as `detach_sceneitem()` does.
    fn remove_internal(&self) {
        self.log(Call::RemoveInternal);
        let scene = self.parent.get();
        self.removed.set(true);
        self.listed.set(false);
        self.parent.set(NULL);
        self.signals.borrow_mut().push(Seen {
            scene,
            removed: self.removed.get(),
            free: self.free(scene),
        });
    }

    fn unlock(&self, scene: u32) {
        self.log(Call::Unlock(scene));
        let index = scene as usize;
        assert!(
            self.audio.borrow()[index] > 0,
            "audio unlocked before it was locked"
        );
        self.audio.borrow_mut()[index] -= 1;
        assert!(
            self.video.borrow()[index] > 0,
            "video unlocked before it was locked"
        );
        self.video.borrow_mut()[index] -= 1;
    }

    fn release(&self) {
        self.log(Call::Release);
        let refs = self.refs.get();
        assert!(refs > 0, "released past zero");
        self.refs.set(refs - 1);
        if refs == 1 {
            let scene = self
                .signals
                .borrow()
                .first()
                .map_or(NULL, |seen| seen.scene);
            *self.destroyed.borrow_mut() = Some(Seen {
                scene,
                removed: self.removed.get(),
                free: self.free(scene),
            });
        }
    }
}

fn locks_free(model: &Model) -> bool {
    [SCENE, GROUP]
        .into_iter()
        .all(|scene| model.free(scene) == (true, true))
}

#[test]
fn remove_signals_and_releases() {
    let item = Model::new(SCENE, 2);
    remove(&item);
    assert_eq!(
        *item.signals.borrow(),
        [Seen {
            scene: SCENE,
            removed: true,
            free: (false, false),
        }]
    );
    assert!(item.removed.get());
    assert!(!item.listed.get());
    assert_eq!(item.refs.get(), 1);
    assert!(item.destroyed.borrow().is_none());
    assert!(locks_free(&item));
}

#[test]
fn removed_item_is_left_alone() {
    let item = Model::new(SCENE, 1);
    item.removed.set(true);
    remove(&item);
    remove(&item);
    assert_eq!(item.calls(), [Call::Removed, Call::Removed]);
    assert!(item.signals.borrow().is_empty());
    assert_eq!(item.refs.get(), 1);
    assert!(item.destroyed.borrow().is_none());
    assert!(locks_free(&item));
}

#[test]
fn second_remove_is_left_alone() {
    let item = Model::new(SCENE, 2);
    remove(&item);
    item.calls.borrow_mut().clear();
    remove(&item);
    assert_eq!(item.calls(), [Call::Removed]);
    assert_eq!(item.signals.borrow().len(), 1);
    assert_eq!(item.refs.get(), 1);
}

#[test]
fn last_release_runs_unlocked() {
    let item = Model::new(SCENE, 1);
    remove(&item);
    assert_eq!(item.signals.borrow()[0].free, (false, false));
    assert_eq!(
        *item.destroyed.borrow(),
        Some(Seen {
            scene: SCENE,
            removed: true,
            free: (true, true),
        })
    );
    assert_eq!(item.refs.get(), 0);
}

#[test]
fn group_item_locks_the_group() {
    let item = Model::new(GROUP, 2);
    remove(&item);
    assert_eq!(
        *item.signals.borrow(),
        [Seen {
            scene: GROUP,
            removed: true,
            free: (false, false),
        }]
    );
    assert_eq!(item.calls()[2], Call::Lock(GROUP));
    assert!(locks_free(&item));
}

/// The parent is read once, before the lock: the unlock goes to that scene
/// though detaching cleared the item's parent.
#[test]
fn unlock_uses_the_parent_read_before_the_lock() {
    let item = Model::new(SCENE, 2);
    remove(&item);
    assert_eq!(item.parent.get(), NULL);
    assert_eq!(
        item.calls(),
        [
            Call::Removed,
            Call::Parent,
            Call::Lock(SCENE),
            Call::RemoveInternal,
            Call::Unlock(SCENE),
            Call::Release,
        ]
    );
}
