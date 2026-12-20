//! Tier 1 mirrors test_scene_video_render.c through the safe core. The model
//! is a scene (a group's or not, whether its size changed, an item list and
//! its video lock), its items (user-visible, a running hide transition) and
//! the graphics state the render touches (the blend state stack and the
//! release list). Every call is logged in order, and the model checks that
//! the list, the walk and the renders run under the video lock with the
//! blend state pushed, and that the release list is started before and
//! released after the lock. A hook can change the list when the walk runs,
//! as the prune does. The real locks, renders and releases stay Tier 2 and
//! Tier 3.

use obs_scene::scene_video_render::{VideoRender, video_render};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    ListInit,
    Lock,
    Unlock,
    IsGroup,
    SizeChanged,
    Update(bool),
    BlendPush,
    BlendReset,
    BlendPop,
    First,
    Next(usize),
    UserVisible(usize),
    HideActive(usize),
    Render(usize),
    Release,
}

#[derive(Clone, Debug, Default)]
struct Item {
    user_visible: bool,
    hide_active: bool,
}

#[derive(Default)]
struct Model {
    is_group: bool,
    size_changed: bool,
    items: Vec<usize>,
    item: Vec<Item>,
    /// The list the scene keeps after the prune and transform walk.
    after_update: Option<Vec<usize>>,
    locked: bool,
    blend_depth: usize,
    list_live: bool,
    log: Vec<Call>,
}

impl Model {
    fn new(is_group: bool) -> Self {
        Self {
            is_group,
            ..Self::default()
        }
    }

    /// An item at the end of the list.
    fn item(&mut self, user_visible: bool, hide_active: bool) -> usize {
        self.item.push(Item {
            user_visible,
            hide_active,
        });
        let item = self.item.len() - 1;
        self.items.push(item);
        item
    }

    fn in_walk(&self, what: &str) {
        assert!(self.locked, "{what} outside the video lock");
        assert_eq!(
            self.blend_depth, 1,
            "{what} with the blend state not pushed"
        );
    }
}

impl VideoRender for Model {
    type Scene = ();
    type Item = usize;

    fn list_init(&mut self) {
        assert!(!self.locked, "list started under the lock");
        assert!(!self.list_live, "list started twice");
        self.list_live = true;
        self.log.push(Call::ListInit);
    }

    fn video_lock(&mut self, _scene: ()) {
        assert!(!self.locked, "video lock taken twice");
        assert!(self.list_live, "lock before the list is started");
        self.locked = true;
        self.log.push(Call::Lock);
    }

    fn video_unlock(&mut self, _scene: ()) {
        assert!(self.locked, "video unlock without the lock");
        assert_eq!(self.blend_depth, 0, "unlock with the blend state pushed");
        self.locked = false;
        self.log.push(Call::Unlock);
    }

    fn is_group(&mut self, _scene: ()) -> bool {
        assert!(self.locked, "is_group read outside the video lock");
        self.log.push(Call::IsGroup);
        self.is_group
    }

    fn size_changed(&mut self, _scene: ()) -> bool {
        assert!(self.locked, "size read outside the video lock");
        self.log.push(Call::SizeChanged);
        self.size_changed
    }

    fn update_transforms(&mut self, _scene: (), size_changed: bool) {
        assert!(self.locked, "walk outside the video lock");
        assert_eq!(self.blend_depth, 0, "walk with the blend state pushed");
        assert!(self.list_live, "walk with no release list");
        self.log.push(Call::Update(size_changed));
        if let Some(items) = self.after_update.take() {
            self.items = items;
        }
    }

    fn blend_push(&mut self) {
        assert!(self.locked, "blend push outside the video lock");
        self.blend_depth += 1;
        self.log.push(Call::BlendPush);
    }

    fn blend_reset(&mut self) {
        self.in_walk("blend reset");
        self.log.push(Call::BlendReset);
    }

    fn blend_pop(&mut self) {
        self.in_walk("blend pop");
        self.blend_depth -= 1;
        self.log.push(Call::BlendPop);
    }

    fn first_item(&mut self, _scene: ()) -> Option<usize> {
        self.in_walk("list read");
        self.log.push(Call::First);
        self.items.first().copied()
    }

    fn next(&mut self, item: usize) -> Option<usize> {
        self.in_walk("list read");
        self.log.push(Call::Next(item));
        let at = self.items.iter().position(|&i| i == item).unwrap();
        self.items.get(at + 1).copied()
    }

    fn user_visible(&mut self, item: usize) -> bool {
        self.in_walk("user_visible read");
        self.log.push(Call::UserVisible(item));
        self.item[item].user_visible
    }

    fn hide_transition_active(&mut self, item: usize) -> bool {
        self.in_walk("hide transition read");
        self.log.push(Call::HideActive(item));
        self.item[item].hide_active
    }

    fn render_item(&mut self, item: usize) {
        self.in_walk("render");
        self.log.push(Call::Render(item));
    }

    fn release_removed(&mut self) {
        assert!(!self.locked, "release under the video lock");
        assert!(self.list_live, "release of no list");
        self.list_live = false;
        self.log.push(Call::Release);
    }
}

fn render(m: &mut Model) -> Vec<Call> {
    m.log.clear();
    video_render(m, ());
    assert!(!m.locked, "the video lock left held");
    assert_eq!(m.blend_depth, 0, "the blend state left pushed");
    assert!(!m.list_live, "the release list left live");
    std::mem::take(&mut m.log)
}

use Call::*;

#[test]
fn empty_scene_runs_the_walk_and_releases_after_the_lock() {
    let mut m = Model::new(false);
    assert_eq!(
        render(&mut m),
        [
            ListInit,
            Lock,
            IsGroup,
            SizeChanged,
            Update(false),
            BlendPush,
            BlendReset,
            First,
            BlendPop,
            Unlock,
            Release,
        ]
    );
}

#[test]
fn scene_size_flag_goes_to_the_walk() {
    let mut m = Model::new(false);
    m.size_changed = true;
    let log = render(&mut m);
    assert_eq!(&log[2..5], [IsGroup, SizeChanged, Update(true)]);
}

#[test]
fn group_scene_skips_the_size_and_the_walk() {
    let mut m = Model::new(true);
    m.size_changed = true;
    let a = m.item(true, false);
    assert_eq!(
        render(&mut m),
        [
            ListInit,
            Lock,
            IsGroup,
            BlendPush,
            BlendReset,
            First,
            UserVisible(a),
            Render(a),
            Next(a),
            BlendPop,
            Unlock,
            Release,
        ]
    );
}

#[test]
fn visible_items_render_in_list_order_without_the_transition_read() {
    let mut m = Model::new(false);
    let a = m.item(true, true);
    let b = m.item(true, false);
    let c = m.item(true, false);
    let log = render(&mut m);
    assert_eq!(
        &log[8..log.len() - 3],
        [
            UserVisible(a),
            Render(a),
            Next(a),
            UserVisible(b),
            Render(b),
            Next(b),
            UserVisible(c),
            Render(c),
            Next(c),
        ]
    );
}

#[test]
fn hidden_item_renders_only_while_its_hide_transition_runs() {
    let mut m = Model::new(false);
    let a = m.item(false, false);
    let b = m.item(false, true);
    let c = m.item(true, false);
    let log = render(&mut m);
    assert_eq!(
        &log[8..log.len() - 3],
        [
            UserVisible(a),
            HideActive(a),
            Next(a),
            UserVisible(b),
            HideActive(b),
            Render(b),
            Next(b),
            UserVisible(c),
            Render(c),
            Next(c),
        ]
    );
}

#[test]
fn walk_sees_the_list_the_prune_left() {
    let mut m = Model::new(false);
    let a = m.item(true, false);
    let b = m.item(true, false);
    let c = m.item(true, false);
    m.after_update = Some(vec![c, a]);
    let log = render(&mut m);
    let renders: Vec<_> = log.iter().filter(|c| matches!(c, Render(_))).collect();
    assert_eq!(renders, [&Render(c), &Render(a)]);
    assert!(!log.contains(&Render(b)));
}

#[test]
fn every_render_is_inside_the_lock_and_the_blend_push() {
    let mut m = Model::new(false);
    for i in 0..8 {
        m.item(i % 3 != 0, i % 2 == 0);
    }
    let log = render(&mut m);
    let at = |call: Call| log.iter().position(|&c| c == call).unwrap();
    let first_render = log.iter().position(|c| matches!(c, Render(_))).unwrap();
    let last_render = log.iter().rposition(|c| matches!(c, Render(_))).unwrap();
    assert!(at(Lock) < at(BlendPush));
    assert!(at(BlendReset) < first_render);
    assert!(last_render < at(BlendPop));
    assert!(at(BlendPop) < at(Unlock));
    assert!(at(Unlock) < at(Release));
    // The model checks the rest call by call; the hidden items with no
    // transition did not render.
    let rendered = log.iter().filter(|c| matches!(c, Render(_))).count();
    let expected = (0..8).filter(|i| i % 3 != 0 || i % 2 == 0).count();
    assert_eq!(rendered, expected);
}
