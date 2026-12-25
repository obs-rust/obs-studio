//! Tier 1 mirrors test_scene_duplicate_item_data.c (and the item data of
//! test_scene_duplicate.c and test_sceneitem_group_ungroup.c) through the
//! safe core. The model keeps each item's visibility, fields, transitions,
//! durations, hotkey bindings and names, crop, lock and private settings,
//! and logs every read and call in order. The real items, setters and
//! hotkeys stay Tier 2 and Tier 3.

use obs_scene::duplicate_item_data::{ItemData, duplicate_item_data, hotkey_name};
use proptest::prelude::*;

#[derive(Clone, Debug, PartialEq)]
enum Call {
    Parent(usize),
    UserVisible(usize),
    Hide(usize),
    CopyFields(usize, usize),
    Transition(usize, bool),
    Duplicate(u32),
    SetTransition(usize, bool, Option<u32>),
    Release(Option<u32>),
    CopyDurations(usize, usize),
    ScenePrivate(usize),
    SaveHotkeys(usize),
    LoadHotkeys(usize, Option<u32>, Option<u32>),
    ItemId(usize),
    SetNames(usize, String, String),
    ReleaseArray(Option<u32>),
    CopyCrop(usize, usize),
    CopyLocked(usize, usize),
    Defer(usize),
    ApplyPrivate(usize, usize),
}
use Call::*;

#[derive(Clone, Debug, Default, PartialEq)]
struct Item {
    parent: usize,
    id: i64,
    visible: bool,
    /// Stands for every plain field the copy carries.
    fields: u32,
    show: Option<u32>,
    hide: Option<u32>,
    durations: (u32, u32),
    /// The show and hide bindings, as the save gives them.
    bindings: (Option<u32>, Option<u32>),
    names: Option<(String, String)>,
    crop: u32,
    locked: bool,
    update_transform: bool,
    private_settings: Vec<u32>,
}

#[derive(Clone, Debug)]
struct Model {
    items: Vec<Item>,
    /// Each scene's privacy.
    private: Vec<bool>,
    /// Transition copies refused (the duplicate gives NULL).
    refuse_copies: bool,
    next_transition: u32,
    calls: Vec<Call>,
}

impl Model {
    fn new(items: Vec<Item>, private: Vec<bool>) -> Self {
        Self {
            items,
            private,
            refuse_copies: false,
            next_transition: 100,
            calls: Vec::new(),
        }
    }
}

impl ItemData for Model {
    type Item = usize;
    type Scene = usize;
    type Transition = u32;
    type Array = Option<u32>;

    fn parent(&mut self, item: usize) -> usize {
        self.calls.push(Parent(item));
        self.items[item].parent
    }

    fn user_visible(&mut self, item: usize) -> bool {
        self.calls.push(UserVisible(item));
        self.items[item].visible
    }

    fn hide(&mut self, item: usize) {
        self.calls.push(Hide(item));
        self.items[item].visible = false;
    }

    fn copy_fields(&mut self, dst: usize, src: usize) {
        self.calls.push(CopyFields(dst, src));
        self.items[dst].fields = self.items[src].fields;
    }

    fn transition(&mut self, item: usize, show: bool) -> Option<u32> {
        self.calls.push(Transition(item, show));
        if show {
            self.items[item].show
        } else {
            self.items[item].hide
        }
    }

    fn duplicate_transition(&mut self, t: u32) -> Option<u32> {
        self.calls.push(Duplicate(t));
        if self.refuse_copies {
            return None;
        }
        self.next_transition += 1;
        Some(self.next_transition)
    }

    fn set_transition(&mut self, item: usize, show: bool, t: Option<u32>) {
        self.calls.push(SetTransition(item, show, t));
        if show {
            self.items[item].show = t;
        } else {
            self.items[item].hide = t;
        }
    }

    fn release_transition(&mut self, t: Option<u32>) {
        self.calls.push(Release(t));
    }

    fn copy_durations(&mut self, dst: usize, src: usize) {
        self.calls.push(CopyDurations(dst, src));
        self.items[dst].durations = self.items[src].durations;
    }

    fn scene_private(&mut self, scene: usize) -> bool {
        self.calls.push(ScenePrivate(scene));
        self.private[scene]
    }

    fn save_hotkeys(&mut self, src: usize) -> (Option<u32>, Option<u32>) {
        self.calls.push(SaveHotkeys(src));
        self.items[src].bindings
    }

    fn load_hotkeys(&mut self, dst: usize, data0: Option<u32>, data1: Option<u32>) {
        self.calls.push(LoadHotkeys(dst, data0, data1));
        // obs_hotkey_pair_load() with two NULL arrays does nothing.
        if data0.is_some() || data1.is_some() {
            self.items[dst].bindings = (data0, data1);
        }
    }

    fn item_id(&mut self, item: usize) -> i64 {
        self.calls.push(ItemId(item));
        self.items[item].id
    }

    fn set_hotkey_names(&mut self, dst: usize, show: &[u8], hide: &[u8]) {
        let show = String::from_utf8(show.to_vec()).unwrap();
        let hide = String::from_utf8(hide.to_vec()).unwrap();
        self.calls.push(SetNames(dst, show.clone(), hide.clone()));
        self.items[dst].names = Some((show, hide));
    }

    fn release_array(&mut self, array: Option<u32>) {
        self.calls.push(ReleaseArray(array));
    }

    fn copy_crop(&mut self, dst: usize, src: usize) {
        self.calls.push(CopyCrop(dst, src));
        self.items[dst].crop = self.items[src].crop;
    }

    fn copy_locked(&mut self, dst: usize, src: usize) {
        self.calls.push(CopyLocked(dst, src));
        self.items[dst].locked = self.items[src].locked;
    }

    fn defer_update(&mut self, item: usize) {
        self.calls.push(Defer(item));
        self.items[item].update_transform = true;
    }

    fn apply_private_settings(&mut self, dst: usize, src: usize) {
        self.calls.push(ApplyPrivate(dst, src));
        let from = self.items[src].private_settings.clone();
        self.items[dst].private_settings.extend(from);
    }
}

/// Item 0 the destination (in scene 0, fresh), item 1 the source item: hidden
/// when `!visible`, both transitions, bindings, a crop, a lock and settings.
fn fixture(visible: bool, private: bool) -> Model {
    Model::new(
        vec![
            Item {
                parent: 0,
                id: 7,
                visible: true,
                ..Item::default()
            },
            Item {
                parent: 1,
                id: 3,
                visible,
                fields: 0xfeed,
                show: Some(1),
                hide: Some(2),
                durations: (250, 750),
                bindings: (Some(11), Some(12)),
                crop: 0x1234,
                locked: true,
                private_settings: vec![42],
                ..Item::default()
            },
        ],
        vec![private, false],
    )
}

fn names(id: i64) -> (String, String) {
    (
        format!("libobs.show_scene_item.{id}"),
        format!("libobs.hide_scene_item.{id}"),
    )
}

/// What `obs_scene_duplicate()` asks: no hotkeys, no deferred update.
#[test]
fn duplicate_copies_the_state_in_order() {
    let mut m = fixture(false, false);
    duplicate_item_data(&mut m, 0, 1, false, false);
    assert_eq!(
        m.calls,
        vec![
            Parent(0),
            UserVisible(1),
            Hide(0),
            CopyFields(0, 1),
            Transition(1, true),
            Duplicate(1),
            SetTransition(0, true, Some(101)),
            Release(Some(101)),
            Release(Some(1)),
            Transition(1, false),
            Duplicate(2),
            SetTransition(0, false, Some(102)),
            Release(Some(102)),
            Release(Some(2)),
            CopyDurations(0, 1),
            CopyCrop(0, 1),
            CopyLocked(0, 1),
            ApplyPrivate(0, 1),
        ]
    );
    let dst = &m.items[0];
    assert!(!dst.visible);
    assert_eq!(dst.fields, 0xfeed);
    assert_eq!((dst.show, dst.hide), (Some(101), Some(102)));
    assert_eq!(dst.durations, (250, 750));
    assert_eq!(dst.bindings, (None, None));
    assert_eq!(dst.names, None);
    assert_eq!(dst.crop, 0x1234);
    assert!(dst.locked);
    assert!(!dst.update_transform);
    assert_eq!(dst.private_settings, vec![42]);
}

#[test]
fn a_visible_item_leaves_the_copy_alone() {
    let mut m = fixture(true, false);
    duplicate_item_data(&mut m, 0, 1, false, false);
    assert!(!m.calls.contains(&Hide(0)));
    assert_eq!(m.calls[..3], [Parent(0), UserVisible(1), CopyFields(0, 1)]);
    assert!(m.items[0].visible);
}

/// What `obs_sceneitem_group_ungroup()` asks: hotkeys renamed after the
/// destination's id, then the deferred update.
#[test]
fn ungroup_copies_hotkeys_and_defers_the_update() {
    let mut m = fixture(true, false);
    duplicate_item_data(&mut m, 0, 1, true, true);
    let (show, hide) = names(7);
    assert_eq!(
        m.calls[13..],
        [
            CopyDurations(0, 1),
            ScenePrivate(0),
            SaveHotkeys(1),
            LoadHotkeys(0, Some(11), Some(12)),
            ItemId(0),
            SetNames(0, show.clone(), hide.clone()),
            ReleaseArray(Some(11)),
            ReleaseArray(Some(12)),
            CopyCrop(0, 1),
            CopyLocked(0, 1),
            Defer(0),
            ApplyPrivate(0, 1),
        ]
    );
    let dst = &m.items[0];
    assert_eq!(dst.bindings, (Some(11), Some(12)));
    assert_eq!(dst.names, Some((show, hide)));
    assert!(dst.update_transform);
}

/// The destination scene's privacy is read only when hotkeys are asked for,
/// from the parent read first; a private scene copies none.
#[test]
fn a_private_scene_copies_no_hotkeys() {
    let mut m = fixture(true, true);
    duplicate_item_data(&mut m, 0, 1, true, true);
    assert!(m.calls.contains(&ScenePrivate(0)));
    assert!(!m.calls.iter().any(|c| matches!(
        c,
        SaveHotkeys(_) | LoadHotkeys(..) | ItemId(_) | SetNames(..) | ReleaseArray(_)
    )));
    assert_eq!(m.items[0].bindings, (None, None));

    let mut m = fixture(true, true);
    duplicate_item_data(&mut m, 0, 1, false, false);
    assert!(!m.calls.contains(&ScenePrivate(0)));
}

/// The parent is read before anything else, so a later change of it does
/// not move the privacy read.
#[test]
fn the_parent_is_read_first() {
    let mut m = fixture(true, false);
    duplicate_item_data(&mut m, 0, 1, true, true);
    assert_eq!(m.calls[0], Parent(0));
    assert_eq!(m.calls.iter().filter(|c| matches!(c, Parent(_))).count(), 1);
}

#[test]
fn missing_transitions_are_skipped_and_refused_copies_set_null() {
    let mut m = fixture(true, false);
    m.items[1].show = None;
    duplicate_item_data(&mut m, 0, 1, false, false);
    assert_eq!(
        m.calls[3..9],
        [
            Transition(1, true),
            Transition(1, false),
            Duplicate(2),
            SetTransition(0, false, Some(101)),
            Release(Some(101)),
            Release(Some(2)),
        ]
    );
    assert_eq!(m.items[0].show, None);

    let mut m = fixture(true, false);
    m.refuse_copies = true;
    m.items[0].show = Some(9);
    duplicate_item_data(&mut m, 0, 1, false, false);
    assert!(m.calls.contains(&SetTransition(0, true, None)));
    assert!(m.calls.contains(&Release(None)));
    assert_eq!((m.items[0].show, m.items[0].hide), (None, None));
}

/// A source item with no pair saves two NULL arrays: they are loaded and
/// released as NULL, and the names are still set.
#[test]
fn null_hotkey_arrays_pass_through() {
    let mut m = fixture(true, false);
    m.items[1].bindings = (None, None);
    duplicate_item_data(&mut m, 0, 1, false, true);
    assert!(m.calls.contains(&LoadHotkeys(0, None, None)));
    assert_eq!(
        m.calls.iter().filter(|c| **c == ReleaseArray(None)).count(),
        2
    );
    assert_eq!(m.items[0].names, Some(names(7)));
    assert!(!m.calls.contains(&Defer(0)));
}

#[test]
fn hotkey_names_print_the_id_like_pri_i64() {
    assert_eq!(hotkey_name(b"show", 0), b"libobs.show_scene_item.0");
    assert_eq!(hotkey_name(b"hide", -5), b"libobs.hide_scene_item.-5");
    assert_eq!(
        hotkey_name(b"show", i64::MIN),
        b"libobs.show_scene_item.-9223372036854775808"
    );
    assert_eq!(
        hotkey_name(b"hide", i64::MAX),
        b"libobs.hide_scene_item.9223372036854775807"
    );
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]
    /// Whatever the flags, the copy ends with the source item's state, the
    /// hotkeys only when asked and allowed, and the private settings last.
    #[test]
    fn every_flag_combination(
        visible in any::<bool>(),
        private in any::<bool>(),
        show in any::<bool>(),
        hide in any::<bool>(),
        refuse in any::<bool>(),
        defer in any::<bool>(),
        hotkeys in any::<bool>(),
        id in any::<i64>(),
    ) {
        let mut m = fixture(visible, private);
        m.items[0].id = id;
        m.refuse_copies = refuse;
        if !show { m.items[1].show = None; }
        if !hide { m.items[1].hide = None; }
        duplicate_item_data(&mut m, 0, 1, defer, hotkeys);

        prop_assert_eq!(m.calls.first(), Some(&Parent(0)));
        prop_assert_eq!(m.calls.last(), Some(&ApplyPrivate(0, 1)));
        let dst = &m.items[0];
        prop_assert_eq!(dst.visible, visible);
        prop_assert_eq!(dst.fields, 0xfeed);
        prop_assert_eq!(dst.show.is_some(), show && !refuse);
        prop_assert_eq!(dst.hide.is_some(), hide && !refuse);
        prop_assert_eq!(dst.durations, (250, 750));
        prop_assert_eq!(dst.crop, 0x1234);
        prop_assert!(dst.locked);
        prop_assert_eq!(dst.update_transform, defer);
        let copied = hotkeys && !private;
        prop_assert_eq!(dst.bindings, if copied { (Some(11), Some(12)) } else { (None, None) });
        prop_assert_eq!(dst.names.clone(), copied.then(|| names(id)));
        prop_assert_eq!(m.calls.contains(&ScenePrivate(0)), hotkeys);
        // Every transition copy is released once, right after it is set,
        // and then the reference to the source item's transition (#7783).
        let sets = m.calls.iter().filter(|c| matches!(c, SetTransition(..))).count();
        let releases = m.calls.iter().filter(|c| matches!(c, Release(_))).count();
        prop_assert_eq!(2 * sets, releases);
        for (i, call) in m.calls.iter().enumerate() {
            if let Transition(1, show) = *call {
                let from = if show { m.items[1].show } else { m.items[1].hide };
                if from.is_some() {
                    prop_assert_eq!(&m.calls[i + 1], &Duplicate(from.unwrap()));
                    prop_assert_eq!(&m.calls[i + 4], &Release(from));
                }
            }
        }
        prop_assert_eq!(sets, usize::from(show) + usize::from(hide));
    }
}
