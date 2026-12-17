//! Tier 1 mirrors test_scene_group_resize.c through the safe core. The model
//! is a canvas 1024 high, scenes (their item lists and stored sizes) and
//! items (a position in absolute or relative coordinates, a size, a scale,
//! centred alignment, a bounds type, the group's deferral count and resize
//! flag) whose box and draw transforms `update_transform` recomputes, the
//! way `update_item_transform()` does in outline: scale, then the position
//! less the alignment offset of the size rounded up and halved in whole
//! pixels. Every call is logged. The real transforms stay Tier 2 and Tier 3.
use obs_graphics::matrix4::Matrix4;
use obs_graphics::vec2::Vec2;
use obs_graphics::vec4::Vec4;
use obs_scene::group_transform::transform_val;
use obs_scene::scene_resize::{Resize, resize_group, resize_scene};

/// A power of two, so relative coordinates convert exactly.
const CANVAS_HEIGHT: f32 = 1024.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Call {
    First(usize),
    Next(usize),
    BoxTransform(usize),
    StoreSize(usize, u32, u32),
    Absolute(usize),
    SizeFromAbsolute(usize),
    Pos(usize),
    SetPos(usize),
    Update(usize),
    GroupScene(usize),
    DeferCount(usize),
    BoundsType(usize),
    DrawTransform(usize),
    ClearGroupResize(usize),
}

#[derive(Clone, Debug)]
struct Item {
    /// In the item's coordinates: pixels, or relative to the canvas height.
    pos: Vec2,
    relative: bool,
    /// The source's size (a group's is its scene's stored size).
    size: Vec2,
    scale: Vec2,
    centred: bool,
    next: Option<usize>,
    box_transform: Matrix4,
    draw_transform: Matrix4,
    /// For a group: its scene.
    group_scene: Option<usize>,
    bounds_type: i32,
    defer: i64,
    group_resize: bool,
}

impl Item {
    fn at(x: f32, y: f32, relative: bool) -> Self {
        let pos = Vec2::new(x, y);
        Self {
            pos: if relative {
                Vec2::new(x / CANVAS_HEIGHT, y / CANVAS_HEIGHT)
            } else {
                pos
            },
            relative,
            size: Vec2::new(100.0, 50.0),
            scale: Vec2::new(1.0, 1.0),
            centred: false,
            next: None,
            box_transform: Matrix4::default(),
            draw_transform: Matrix4::default(),
            group_scene: None,
            bounds_type: 0,
            defer: 0,
            group_resize: true,
        }
    }

    fn absolute_pos(&self) -> Vec2 {
        if self.relative {
            Vec2::new(self.pos.x * CANVAS_HEIGHT, self.pos.y * CANVAS_HEIGHT)
        } else {
            self.pos
        }
    }
}

#[derive(Clone, Debug, Default)]
struct Scene {
    first: Option<usize>,
    cx: u32,
    cy: u32,
}

#[derive(Debug, Default)]
struct Model {
    items: Vec<Item>,
    scenes: Vec<Scene>,
    calls: Vec<Call>,
}

fn matrix(scale: Vec2, size: Vec2, t: Vec2) -> Matrix4 {
    Matrix4::new(
        Vec4::new(scale.x * size.x, 0.0, 0.0, 0.0),
        Vec4::new(0.0, scale.y * size.y, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 1.0, 0.0),
        Vec4::new(t.x, t.y, 0.0, 1.0),
    )
}

impl Model {
    fn scene(&mut self) -> usize {
        self.scenes.push(Scene::default());
        self.scenes.len() - 1
    }

    /// Appends `item` to `scene`'s list.
    fn add(&mut self, scene: usize, item: Item) -> usize {
        self.items.push(item);
        let id = self.items.len() - 1;
        match self.scenes[scene].first {
            None => self.scenes[scene].first = Some(id),
            Some(mut last) => {
                while let Some(next) = self.items[last].next {
                    last = next;
                }
                self.items[last].next = Some(id);
            }
        }
        self.refresh(id);
        id
    }

    /// A group item in `parent`'s list over a new scene holding `children`.
    fn group(&mut self, parent: usize, at: Item, children: Vec<Item>) -> (usize, usize) {
        let scene = self.scene();
        for child in children {
            self.add(scene, child);
        }
        let mut group = at;
        group.group_scene = Some(scene);
        group.size = Vec2::new(0.0, 0.0);
        (self.add(parent, group), scene)
    }

    /// `update_item_transform()`, in outline.
    fn refresh(&mut self, id: usize) {
        let size = match self.items[id].group_scene {
            Some(scene) => Vec2::new(self.scenes[scene].cx as f32, self.scenes[scene].cy as f32),
            None => self.items[id].size,
        };
        let item = &mut self.items[id];
        item.size = size;
        let pos = item.absolute_pos();
        let offset = if item.centred {
            let w = (size.x * item.scale.x).ceil() as i32 / 2;
            let h = (size.y * item.scale.y).ceil() as i32 / 2;
            Vec2::new(w as f32, h as f32)
        } else {
            Vec2::new(0.0, 0.0)
        };
        let t = Vec2::new(pos.x - offset.x, pos.y - offset.y);
        item.draw_transform = matrix(item.scale, Vec2::new(1.0, 1.0), t);
        item.box_transform = matrix(item.scale, size, t);
    }

    /// The canvas position of corner `corner` of `child`'s box, through its
    /// group's draw transform.
    fn on_canvas(&self, group: usize, child: usize, corner: Vec2) -> Vec2 {
        let in_group = transform_val(corner, &self.items[child].box_transform);
        transform_val(in_group, &self.items[group].draw_transform)
    }
}

impl Resize for Model {
    type Item = usize;
    type Scene = usize;

    fn first_item(&mut self, scene: usize) -> Option<usize> {
        self.calls.push(Call::First(scene));
        self.scenes[scene].first
    }

    fn next(&mut self, item: usize) -> Option<usize> {
        self.calls.push(Call::Next(item));
        self.items[item].next
    }

    fn box_transform(&mut self, item: usize) -> Matrix4 {
        self.calls.push(Call::BoxTransform(item));
        self.items[item].box_transform
    }

    fn store_size(&mut self, scene: usize, cx: u32, cy: u32) {
        self.calls.push(Call::StoreSize(scene, cx, cy));
        self.scenes[scene].cx = cx;
        self.scenes[scene].cy = cy;
    }

    fn absolute_coordinates(&mut self, item: usize) -> bool {
        self.calls.push(Call::Absolute(item));
        !self.items[item].relative
    }

    fn size_from_absolute(&mut self, item: usize, v: Vec2) -> Vec2 {
        self.calls.push(Call::SizeFromAbsolute(item));
        Vec2::new(v.x / CANVAS_HEIGHT, v.y / CANVAS_HEIGHT)
    }

    fn pos(&mut self, item: usize) -> Vec2 {
        self.calls.push(Call::Pos(item));
        self.items[item].pos
    }

    fn set_pos(&mut self, item: usize, pos: Vec2) {
        self.calls.push(Call::SetPos(item));
        self.items[item].pos = pos;
    }

    fn update_transform(&mut self, item: usize) {
        self.calls.push(Call::Update(item));
        self.refresh(item);
    }

    fn group_scene(&mut self, group: usize) -> usize {
        self.calls.push(Call::GroupScene(group));
        self.items[group].group_scene.expect("a group")
    }

    fn defer_count(&mut self, group: usize) -> i64 {
        self.calls.push(Call::DeferCount(group));
        self.items[group].defer
    }

    fn bounds_type(&mut self, group: usize) -> i32 {
        self.calls.push(Call::BoundsType(group));
        self.items[group].bounds_type
    }

    fn draw_transform(&mut self, group: usize) -> Matrix4 {
        self.calls.push(Call::DrawTransform(group));
        self.items[group].draw_transform
    }

    fn clear_group_resize(&mut self, group: usize) {
        self.calls.push(Call::ClearGroupResize(group));
        self.items[group].group_resize = false;
    }
}

fn assert_near(actual: Vec2, x: f32, y: f32, what: &str) {
    assert!(
        (actual.x - x).abs() <= 0.01 && (actual.y - y).abs() <= 0.01,
        "{what}: expected ({x}, {y}), got {actual:?}"
    );
}

/// A scene holding a group of two 100x50 boxes, at (700, 400) and
/// (1000, 600) inside a group drawn at the origin, before any resize.
fn fixture(relative: bool) -> (Model, usize, usize, [usize; 2]) {
    let mut m = Model::default();
    let scene = m.scene();
    let (group, group_scene) = m.group(
        scene,
        Item::at(0.0, 0.0, relative),
        vec![
            Item::at(700.0, 400.0, relative),
            Item::at(1000.0, 600.0, relative),
        ],
    );
    let first = m.scenes[group_scene].first.unwrap();
    let second = m.items[first].next.unwrap();
    m.calls.clear();
    (m, group, group_scene, [first, second])
}

/// Removes the first child of the group's scene, as
/// obs_sceneitem_group_remove_item() does before it resizes.
fn remove_first(m: &mut Model, group_scene: usize) {
    let first = m.scenes[group_scene].first.unwrap();
    m.scenes[group_scene].first = m.items[first].next;
}

#[test]
fn empty_scene_stores_zero() {
    let mut m = Model::default();
    let scene = m.scene();
    m.scenes[scene].cx = 7;
    m.scenes[scene].cy = 9;
    resize_scene(&mut m, scene);
    assert_eq!(m.calls, [Call::First(scene), Call::StoreSize(scene, 0, 0)]);
    assert_eq!((m.scenes[scene].cx, m.scenes[scene].cy), (0, 0));
}

/// The last child gone: 0x0, and the group itself is left alone, its
/// resize flag included.
#[test]
fn empty_group_stores_zero_and_stays() {
    for relative in [false, true] {
        let (mut m, group, group_scene, _) = fixture(relative);
        resize_group(&mut m, group, false);
        let pos = m.items[group].pos;
        remove_first(&mut m, group_scene);
        remove_first(&mut m, group_scene);
        m.items[group].group_resize = true;
        m.calls.clear();
        resize_group(&mut m, group, false);
        assert_eq!(
            m.calls,
            [
                Call::GroupScene(group),
                Call::DeferCount(group),
                Call::First(group_scene),
                Call::StoreSize(group_scene, 0, 0),
            ]
        );
        assert_eq!(m.items[group].pos, pos);
        assert!(m.items[group].group_resize);
    }
}

#[test]
fn scene_children_move_to_origin() {
    for relative in [false, true] {
        let (mut m, _, group_scene, [a, b]) = fixture(relative);
        resize_scene(&mut m, group_scene);
        assert_near(m.items[a].absolute_pos(), 0.0, 0.0, "first child");
        assert_near(m.items[b].absolute_pos(), 300.0, 200.0, "second child");
        assert_eq!(
            (m.scenes[group_scene].cx, m.scenes[group_scene].cy),
            (400, 250)
        );
    }
}

/// resize_scene() never reads the group fields.
#[test]
fn scene_resize_reads_no_group() {
    let (mut m, _, group_scene, _) = fixture(false);
    resize_scene(&mut m, group_scene);
    assert!(!m.calls.iter().any(|call| matches!(
        call,
        Call::GroupScene(_)
            | Call::DeferCount(_)
            | Call::BoundsType(_)
            | Call::DrawTransform(_)
            | Call::ClearGroupResize(_)
    )));
}

#[test]
fn group_moves_so_children_stay() {
    for relative in [false, true] {
        let (mut m, group, group_scene, [a, b]) = fixture(relative);
        resize_group(&mut m, group, false);
        assert_near(m.items[group].absolute_pos(), 700.0, 400.0, "group");
        assert_near(m.items[a].absolute_pos(), 0.0, 0.0, "first child");
        assert_near(m.items[b].absolute_pos(), 300.0, 200.0, "second child");
        assert_near(
            m.on_canvas(group, b, Vec2::new(0.0, 0.0)),
            1000.0,
            600.0,
            "on canvas",
        );
        assert!(!m.items[group].group_resize);

        let before = m.on_canvas(group, b, Vec2::new(1.0, 1.0));
        remove_first(&mut m, group_scene);
        resize_group(&mut m, group, false);
        assert_near(m.items[b].absolute_pos(), 0.0, 0.0, "second child");
        assert_near(m.items[group].absolute_pos(), 1000.0, 600.0, "group");
        assert_eq!(
            (m.scenes[group_scene].cx, m.scenes[group_scene].cy),
            (100, 50)
        );
        assert_near(
            m.on_canvas(group, b, Vec2::new(1.0, 1.0)),
            before.x,
            before.y,
            "on canvas",
        );
    }
}

/// Scaled and centred, with fractional positions: the move is measured with
/// the draw transform after the update, so the rounded, halved size of the
/// new alignment offset does not move the child.
#[test]
fn transformed_group_keeps_child() {
    for relative in [false, true] {
        let mut m = Model::default();
        let scene = m.scene();
        let mut at = Item::at(50.0, 60.0, relative);
        at.scale = Vec2::new(1.5, 2.0);
        at.centred = true;
        let (group, group_scene) = m.group(
            scene,
            at,
            vec![
                Item::at(7.3, 11.9, relative),
                Item::at(140.2, 90.6, relative),
            ],
        );
        resize_group(&mut m, group, false);
        let b = m.items[m.scenes[group_scene].first.unwrap()].next.unwrap();
        let before = m.on_canvas(group, b, Vec2::new(0.0, 0.0));
        remove_first(&mut m, group_scene);
        resize_group(&mut m, group, false);
        let after = m.on_canvas(group, b, Vec2::new(0.0, 0.0));
        assert_near(after, before.x, before.y, "second child on the canvas");
    }
}

#[test]
fn bounded_group_keeps_position() {
    for relative in [false, true] {
        let (mut m, group, group_scene, [_, b]) = fixture(relative);
        m.items[group].bounds_type = 1;
        resize_group(&mut m, group, false);
        assert_near(m.items[group].absolute_pos(), 0.0, 0.0, "bounded group");
        assert_near(m.items[b].absolute_pos(), 300.0, 200.0, "second child");
        assert_eq!(
            (m.scenes[group_scene].cx, m.scenes[group_scene].cy),
            (400, 250)
        );
        assert!(!m.items[group].group_resize);
    }
}

#[test]
fn scene_size_change_keeps_position() {
    for relative in [false, true] {
        let (mut m, group, group_scene, [_, b]) = fixture(relative);
        resize_group(&mut m, group, true);
        assert_near(m.items[group].absolute_pos(), 0.0, 0.0, "group");
        assert_near(m.items[b].absolute_pos(), 300.0, 200.0, "second child");
        assert_eq!(
            (m.scenes[group_scene].cx, m.scenes[group_scene].cy),
            (400, 250)
        );
        assert!(!m.items[group].group_resize);
    }
}

/// A deferred group reads its scene and its count, and nothing else; a
/// count that is not positive does not defer.
#[test]
fn deferred_group_does_nothing() {
    let (mut m, group, group_scene, [a, _]) = fixture(false);
    m.items[group].defer = 1;
    resize_group(&mut m, group, false);
    assert_eq!(m.calls, [Call::GroupScene(group), Call::DeferCount(group)]);
    assert_near(m.items[a].pos, 700.0, 400.0, "first child");
    assert_eq!((m.scenes[group_scene].cx, m.scenes[group_scene].cy), (0, 0));
    assert!(m.items[group].group_resize);

    m.items[group].defer = -1;
    resize_group(&mut m, group, false);
    assert_near(m.items[group].pos, 700.0, 400.0, "group");
    assert!(!m.items[group].group_resize);
}

/// The first item alone decides whether the minimum is converted to
/// relative coordinates; every item is moved by that one value.
#[test]
fn first_item_decides_coordinates() {
    let mut m = Model::default();
    let scene = m.scene();
    let a = m.add(scene, Item::at(700.0, 400.0, false));
    let b = m.add(scene, Item::at(1000.0, 600.0, true));
    let b_pos = m.items[b].pos;
    resize_scene(&mut m, scene);
    assert_near(m.items[a].pos, 0.0, 0.0, "absolute first");
    assert_eq!(m.items[b].pos, Vec2::new(b_pos.x - 700.0, b_pos.y - 400.0));
    assert!(!m.calls.contains(&Call::SizeFromAbsolute(a)));

    let mut m = Model::default();
    let scene = m.scene();
    let a = m.add(scene, Item::at(700.0, 400.0, true));
    let b = m.add(scene, Item::at(1000.0, 600.0, false));
    resize_scene(&mut m, scene);
    assert_near(m.items[a].absolute_pos(), 0.0, 0.0, "relative first");
    let min_rel = Vec2::new(700.0 / CANVAS_HEIGHT, 400.0 / CANVAS_HEIGHT);
    assert_eq!(
        m.items[b].pos,
        Vec2::new(1000.0 - min_rel.x, 600.0 - min_rel.y)
    );
    assert!(m.calls.contains(&Call::SizeFromAbsolute(a)));
    assert!(!m.calls.contains(&Call::SizeFromAbsolute(b)));
}

/// Every call of a group resize, in order.
#[test]
fn call_order() {
    for (relative, bounds_type, scene_resize) in [
        (false, 0, false),
        (true, 0, false),
        (false, 2, false),
        (true, 0, true),
    ] {
        let (mut m, group, gs, [a, b]) = fixture(relative);
        m.items[group].bounds_type = bounds_type;
        resize_group(&mut m, group, scene_resize);
        let mut expected = vec![
            Call::GroupScene(group),
            Call::DeferCount(group),
            Call::First(gs),
            Call::BoxTransform(a),
            Call::Next(a),
            Call::BoxTransform(b),
            Call::Next(b),
            Call::First(gs),
            Call::Absolute(a),
        ];
        if relative {
            expected.push(Call::SizeFromAbsolute(a));
        }
        expected.extend([
            Call::Pos(a),
            Call::SetPos(a),
            Call::Update(a),
            Call::Next(a),
            Call::Pos(b),
            Call::SetPos(b),
            Call::Update(b),
            Call::Next(b),
            Call::StoreSize(gs, 400, 250),
            Call::BoundsType(group),
        ]);
        if bounds_type == 0 && !scene_resize {
            expected.extend([
                Call::DrawTransform(group),
                Call::Update(group),
                Call::DrawTransform(group),
                Call::Absolute(group),
            ]);
            if relative {
                expected.push(Call::SizeFromAbsolute(group));
            }
            expected.extend([Call::Pos(group), Call::SetPos(group)]);
        }
        expected.extend([Call::ClearGroupResize(group), Call::Update(group)]);
        assert_eq!(
            m.calls, expected,
            "relative {relative}, bounds {bounds_type}"
        );
    }
}
