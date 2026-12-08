//! Tier 1 for obs_sceneitem_set_visible over a modeled item. The real
//! transitions, signal, audio queue and active-child list stay in Tier 2
//! (test_scene_item_set_visibility, test_scene_audio_actions,
//! test_group_active_refs, ...) and the Tier 3 parity probe.
use obs_scene::item_set_visible::{self as sv, GroupChild, VisibleItem};

#[derive(Default)]
struct Child {
    visible: bool,
    transitions: Vec<bool>,
}

impl GroupChild for Child {
    fn visible(&self) -> bool {
        self.visible
    }
    fn do_transition(&mut self, visible: bool) {
        self.transitions.push(visible);
    }
}

#[derive(Default)]
struct Item {
    user_visible: bool,
    parent: bool,
    group: bool,
    audio: bool,
    refs: i64,
    add_fails: bool,
    children: Vec<Child>,
    log: Vec<String>,
}

impl Item {
    fn parented() -> Self {
        Item {
            parent: true,
            ..Item::default()
        }
    }
}

impl VisibleItem for Item {
    fn now(&mut self) -> u64 {
        self.log.push("now".into());
        42
    }
    fn user_visible(&self) -> bool {
        self.user_visible
    }
    fn has_parent(&self) -> bool {
        self.parent
    }
    fn do_transition(&mut self, visible: bool) {
        assert_ne!(self.user_visible, visible, "transition before the store");
        self.log.push(format!("transition {visible}"));
    }
    fn is_group(&self) -> bool {
        self.group
    }
    fn transition_group_children(&mut self, visible: bool) {
        self.log.push(format!("children {visible}"));
        let mut children = std::mem::take(&mut self.children);
        for child in &mut children {
            assert!(sv::transition_child(Some(child), visible));
        }
        self.children = children;
    }
    fn set_user_visible(&mut self, visible: bool) {
        self.user_visible = visible;
        self.log.push(format!("user_visible {visible}"));
    }
    fn take_active_ref(&mut self) -> bool {
        self.refs += 1;
        self.log.push(format!("inc {}", self.refs));
        self.refs == 1
    }
    fn dec_active_refs(&mut self) {
        self.refs -= 1;
        self.log.push(format!("dec {}", self.refs));
    }
    fn add_active_child(&mut self) -> bool {
        self.log.push("add".into());
        !self.add_fails
    }
    fn signal_visible(&mut self, visible: bool) {
        self.log.push(format!("signal {visible}"));
    }
    fn has_audio(&self) -> bool {
        self.audio
    }
    fn push_audio_action(&mut self, visible: bool, timestamp: u64) {
        self.log.push(format!("action {visible} {timestamp}"));
    }
    fn set_visibility(&mut self, visible: bool) {
        self.log.push(format!("visibility {visible}"));
    }
}

#[test]
fn null_unchanged_and_parentless_items_return_false() {
    assert!(!sv::set_visible(None::<&mut Item>, true));
    assert!(!sv::set_visible(None::<&mut Item>, false));

    let mut item = Item::parented();
    assert!(!sv::set_visible(Some(&mut item), false));
    assert_eq!(item.log, ["now"], "an unchanged request does nothing");

    let mut item = Item::default();
    assert!(!sv::set_visible(Some(&mut item), true));
    assert_eq!(item.log, ["now"], "no parent: nothing changes");
    assert!(!item.user_visible);
}

#[test]
fn show_video_item_takes_first_ref_and_applies_at_once() {
    let mut item = Item::parented();
    assert!(sv::set_visible(Some(&mut item), true));
    assert_eq!(
        item.log,
        [
            "now",
            "transition true",
            "user_visible true",
            "inc 1",
            "add",
            "signal true",
            "visibility true"
        ]
    );
}

#[test]
fn show_with_refs_already_held_skips_the_active_child() {
    let mut item = Item {
        refs: 1,
        ..Item::parented()
    };
    assert!(sv::set_visible(Some(&mut item), true));
    assert_eq!(item.refs, 2);
    assert!(!item.log.iter().any(|e| e == "add"));
    assert!(item.log.iter().any(|e| e == "signal true"));
}

#[test]
fn hide_leaves_refs_and_audio_items_queue_a_timed_action() {
    let mut item = Item {
        user_visible: true,
        refs: 1,
        audio: true,
        ..Item::parented()
    };
    assert!(sv::set_visible(Some(&mut item), false));
    assert_eq!(item.refs, 1, "hiding never drops a reference here");
    assert_eq!(
        item.log,
        [
            "now",
            "transition false",
            "user_visible false",
            "signal false",
            "action false 42"
        ]
    );
}

#[test]
fn failed_active_child_returns_the_ref_and_keeps_the_stored_request() {
    let mut item = Item {
        add_fails: true,
        audio: true,
        ..Item::parented()
    };
    assert!(!sv::set_visible(Some(&mut item), true));
    assert_eq!(item.refs, 0);
    assert!(item.user_visible, "characterized, not endorsed");
    assert_eq!(
        item.log,
        [
            "now",
            "transition true",
            "user_visible true",
            "inc 1",
            "add",
            "dec 0"
        ]
    );
}

#[test]
fn group_transitions_only_its_visible_children_before_the_store() {
    let mut item = Item {
        group: true,
        children: vec![
            Child {
                visible: true,
                ..Child::default()
            },
            Child::default(),
            Child {
                visible: true,
                ..Child::default()
            },
        ],
        ..Item::parented()
    };
    assert!(sv::set_visible(Some(&mut item), true));
    assert_eq!(
        &item.log[..4],
        [
            "now",
            "transition true",
            "children true",
            "user_visible true"
        ]
    );
    let got: Vec<_> = item
        .children
        .iter()
        .map(|c| c.transitions.clone())
        .collect();
    assert_eq!(got, [vec![true], vec![], vec![true]]);
}

#[test]
fn group_child_callback_skips_null_and_always_continues() {
    assert!(sv::transition_child(None::<&mut Child>, true));
    let mut hidden = Child::default();
    assert!(sv::transition_child(Some(&mut hidden), false));
    assert!(hidden.transitions.is_empty());
    let mut shown = Child {
        visible: true,
        ..Child::default()
    };
    assert!(sv::transition_child(Some(&mut shown), false));
    assert_eq!(shown.transitions, [false]);
}
