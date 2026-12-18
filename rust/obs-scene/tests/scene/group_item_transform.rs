//! Tier 1 mirrors test_scene_group_item_transform.c (and the group cases of
//! test_sceneitem_group_add_remove.c, test_sceneitem_group_ungroup.c and
//! test_scene_save.c) through the safe core. The model keeps each item's
//! position, scale, rotation and coordinate flag, converts with a fixed
//! scene size, folds with the real `group_transform()` math and logs every
//! read and call in order. The real items, conversions and fold stay Tier 2
//! and Tier 3.

use obs_graphics::matrix4::Matrix4;
use obs_graphics::vec2::Vec2;
use obs_graphics::vec4::Vec4;
use obs_scene::group_item_transform::{GroupItemTransform, Xform, apply, remove, ungrouped};
use obs_scene::group_transform::group_transform;
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Call {
    Absolute(usize),
    HasParent(usize),
    Read(usize),
    Write(usize),
    SizeTo(usize),
    PosTo(usize),
    SizeFrom(usize),
    PosFrom(usize),
    Draw(usize),
    Invert,
    Rot(usize),
    Fold(f32),
    Update(usize),
}
use Call::*;

#[derive(Clone, Copy, Debug)]
struct ItemState {
    x: Xform,
    /// The flag each read answers, in turn (the last one repeats).
    absolute: [bool; 2],
    parent: bool,
    draw: Matrix4,
}

#[derive(Clone, Debug)]
struct Model {
    items: Vec<ItemState>,
    absolute_reads: Vec<usize>,
    calls: Vec<Call>,
}

/// The scene size the conversions use.
const CX: f32 = 1920.0;
const CY: f32 = 1080.0;

impl Model {
    fn new(items: Vec<ItemState>) -> Self {
        let absolute_reads = vec![0; items.len()];
        Self {
            items,
            absolute_reads,
            calls: Vec::new(),
        }
    }
}

impl GroupItemTransform for Model {
    type Item = usize;
    type Matrix = Matrix4;

    fn absolute_coordinates(&mut self, item: usize) -> bool {
        self.calls.push(Absolute(item));
        let n = self.absolute_reads[item].min(1);
        self.absolute_reads[item] += 1;
        self.items[item].absolute[n]
    }

    fn has_parent(&mut self, item: usize) -> bool {
        self.calls.push(HasParent(item));
        self.items[item].parent
    }

    fn item_xform(&mut self, item: usize) -> Xform {
        self.calls.push(Read(item));
        self.items[item].x
    }

    fn set_item_xform(&mut self, item: usize, x: Xform) {
        self.calls.push(Write(item));
        self.items[item].x = x;
    }

    fn size_to_absolute(&mut self, v: Vec2, item: usize) -> Vec2 {
        self.calls.push(SizeTo(item));
        Vec2::new(v.x * CY / 2.0, v.y * CY / 2.0)
    }

    fn pos_to_absolute(&mut self, v: Vec2, item: usize) -> Vec2 {
        self.calls.push(PosTo(item));
        Vec2::new((v.x * CY + CX) / 2.0, (v.y * CY + CY) / 2.0)
    }

    fn size_from_absolute(&mut self, v: Vec2, item: usize) -> Vec2 {
        self.calls.push(SizeFrom(item));
        Vec2::new(2.0 * v.x / CY, 2.0 * v.y / CY)
    }

    fn pos_from_absolute(&mut self, v: Vec2, item: usize) -> Vec2 {
        self.calls.push(PosFrom(item));
        Vec2::new((2.0 * v.x - CX) / CY, 2.0 * v.y / CY - 1.0)
    }

    fn draw_transform(&mut self, group: usize) -> Matrix4 {
        self.calls.push(Draw(group));
        self.items[group].draw
    }

    fn invert(&mut self, m: Matrix4) -> Matrix4 {
        self.calls.push(Invert);
        invert_affine(&m)
    }

    fn group_rot(&mut self, group: usize) -> f32 {
        self.calls.push(Rot(group));
        self.items[group].x.rot
    }

    fn fold(&mut self, m: Matrix4, x: Xform, rot_delta: f32) -> Xform {
        self.calls.push(Fold(rot_delta));
        let out = group_transform(&m, x.pos, x.scale, x.rot, rot_delta);
        Xform {
            pos: out.pos,
            scale: out.scale,
            rot: out.rot,
        }
    }

    fn update_transform(&mut self, item: usize) {
        self.calls.push(Update(item));
    }
}

/// A group's draw transform: uniform scale `s`, a quarter turn when `turn`,
/// then a translation.
fn draw(s: f32, turn: bool, tx: f32, ty: f32) -> Matrix4 {
    let (c, n) = if turn { (0.0, 1.0) } else { (1.0, 0.0) };
    Matrix4::new(
        Vec4::new(c * s, n * s, 0.0, 0.0),
        Vec4::new(-n * s, c * s, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 1.0, 0.0),
        Vec4::new(tx, ty, 0.0, 1.0),
    )
}

/// The inverse of a 2D similarity with translation (what `matrix4_inv()`
/// gives for one).
fn invert_affine(m: &Matrix4) -> Matrix4 {
    let (a, b, c, d) = (m.x.x, m.x.y, m.y.x, m.y.y);
    let det = a * d - b * c;
    let (ia, ib, ic, id) = (d / det, -b / det, -c / det, a / det);
    let (tx, ty) = (m.t.x, m.t.y);
    Matrix4::new(
        Vec4::new(ia, ib, 0.0, 0.0),
        Vec4::new(ic, id, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 1.0, 0.0),
        Vec4::new(-(tx * ia + ty * ic), -(tx * ib + ty * id), 0.0, 1.0),
    )
}

fn xform(px: f32, py: f32, sx: f32, sy: f32, rot: f32) -> Xform {
    Xform {
        pos: Vec2::new(px, py),
        scale: Vec2::new(sx, sy),
        rot,
    }
}

/// Item 0 is the child, item 1 the group (rotated 90, doubled, moved).
fn fixture(absolute: bool, parent: bool) -> Model {
    Model::new(vec![
        ItemState {
            x: if absolute {
                xform(300.0, 200.0, 1.5, 0.75, 20.0)
            } else {
                xform(-0.5, -0.25, 0.25, 0.125, 20.0)
            },
            absolute: [absolute; 2],
            parent,
            draw: Matrix4::default(),
        },
        ItemState {
            x: xform(500.0, 100.0, 2.0, 2.0, 90.0),
            absolute: [true; 2],
            parent: true,
            draw: draw(2.0, true, 500.0, 100.0),
        },
    ])
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-3 * (1.0 + a.abs().max(b.abs()))
}

fn assert_xform_near(a: Xform, b: Xform) {
    assert!(
        near(a.pos.x, b.pos.x)
            && near(a.pos.y, b.pos.y)
            && near(a.scale.x, b.scale.x)
            && near(a.scale.y, b.scale.y)
            && near(a.rot, b.rot),
        "{a:?} != {b:?}"
    );
}

#[test]
fn remove_relative_converts_folds_and_writes_back() {
    let mut m = fixture(false, true);
    let before = m.items[0].x;
    remove(&mut m, Some(1), 0);
    assert_eq!(
        m.calls,
        vec![
            HasParent(0),
            Read(0),
            Absolute(0),
            SizeTo(0),
            PosTo(0),
            Draw(1),
            Rot(1),
            Fold(90.0),
            Absolute(0),
            SizeFrom(0),
            PosFrom(0),
            Write(0),
            Update(0),
        ]
    );
    // Rotation gains the group's; scale doubles (a relative scale too).
    let after = m.items[0].x;
    assert!(near(after.rot, before.rot + 90.0));
    assert!(near(after.scale.x, before.scale.x * 2.0));
    assert!(near(after.scale.y, before.scale.y * 2.0));
}

#[test]
fn remove_absolute_skips_the_conversions() {
    let mut m = fixture(true, true);
    remove(&mut m, Some(1), 0);
    assert_eq!(
        m.calls,
        vec![
            HasParent(0),
            Read(0),
            Absolute(0),
            Draw(1),
            Rot(1),
            Fold(90.0),
            Absolute(0),
            Write(0),
            Update(0),
        ]
    );
    // (300, 200) through a quarter turn, doubled, then moved by (500, 100).
    assert_xform_near(m.items[0].x, xform(100.0, 700.0, 3.0, 1.5, 110.0));
}

#[test]
fn remove_without_parent_or_group_does_nothing() {
    let mut m = fixture(false, false);
    let before = m.items[0].x;
    remove(&mut m, Some(1), 0);
    assert_eq!(m.calls, vec![HasParent(0)]);
    assert_eq!(m.items[0].x, before);

    let mut m = fixture(false, true);
    remove(&mut m, None, 0);
    assert_eq!(m.calls, vec![HasParent(0)]);
    assert_eq!(m.items[0].x, before);
}

#[test]
fn apply_relative_folds_the_inverse() {
    let mut m = fixture(false, true);
    let before = m.items[0].x;
    apply(&mut m, 0, 1);
    assert_eq!(
        m.calls,
        vec![
            Read(0),
            Absolute(0),
            SizeTo(0),
            PosTo(0),
            Draw(1),
            Invert,
            Rot(1),
            Fold(-90.0),
            Absolute(0),
            SizeFrom(0),
            PosFrom(0),
            Write(0),
            Update(0),
        ]
    );
    let after = m.items[0].x;
    assert!(near(after.rot, before.rot - 90.0));
    assert!(near(after.scale.x, before.scale.x / 2.0));
}

#[test]
fn apply_absolute_skips_the_conversions_and_has_no_parent_check() {
    let mut m = fixture(true, false);
    apply(&mut m, 0, 1);
    assert_eq!(
        m.calls,
        vec![
            Read(0),
            Absolute(0),
            Draw(1),
            Invert,
            Rot(1),
            Fold(-90.0),
            Absolute(0),
            Write(0),
            Update(0),
        ]
    );
}

#[test]
fn ungrouped_returns_without_writing() {
    let mut m = fixture(false, true);
    let before = m.items[0].x;
    let out = ungrouped(&mut m, 1, 0, before);
    assert_eq!(
        m.calls,
        vec![
            Absolute(0),
            SizeTo(0),
            PosTo(0),
            Draw(1),
            Rot(1),
            Fold(90.0),
            Absolute(0),
            SizeFrom(0),
            PosFrom(0),
        ]
    );
    assert_eq!(m.items[0].x, before);

    // The same values a removal writes.
    let mut r = fixture(false, true);
    remove(&mut r, Some(1), 0);
    assert_eq!(out, r.items[0].x);
}

/// The flag is read again after the fold: a change in between converts
/// only one way, as the original does.
#[test]
fn absolute_flag_is_read_twice() {
    let mut m = fixture(false, true);
    m.items[0].absolute = [true, false];
    remove(&mut m, Some(1), 0);
    assert_eq!(
        m.calls,
        vec![
            HasParent(0),
            Read(0),
            Absolute(0),
            Draw(1),
            Rot(1),
            Fold(90.0),
            Absolute(0),
            SizeFrom(0),
            PosFrom(0),
            Write(0),
            Update(0),
        ]
    );

    let mut m = fixture(false, true);
    m.items[0].absolute = [false, true];
    apply(&mut m, 0, 1);
    assert_eq!(
        m.calls,
        vec![
            Read(0),
            Absolute(0),
            SizeTo(0),
            PosTo(0),
            Draw(1),
            Invert,
            Rot(1),
            Fold(-90.0),
            Absolute(0),
            Write(0),
            Update(0),
        ]
    );
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]
    /// Taking an item out of a group and putting it back gives its values
    /// again (uniform group scale, so the fold loses nothing).
    #[test]
    fn remove_then_apply_round_trips(
        absolute in any::<bool>(),
        px in -2.0f32..2.0, py in -2.0f32..2.0,
        sx in 0.1f32..3.0, sy in 0.1f32..3.0,
        rot in -180.0f32..180.0,
        gs in 0.5f32..3.0, turn in any::<bool>(),
        tx in -500.0f32..500.0, ty in -500.0f32..500.0,
    ) {
        let mut m = fixture(absolute, true);
        let scale = if absolute { 500.0 } else { 1.0 };
        m.items[0].x = xform(px * scale, py * scale, sx, sy, rot);
        m.items[1].draw = draw(gs, turn, tx, ty);
        let before = m.items[0].x;
        remove(&mut m, Some(1), 0);
        apply(&mut m, 0, 1);
        let after = m.items[0].x;
        let tol = |a: f32, b: f32, s: f32| (a - b).abs() <= 1e-2 * s;
        prop_assert!(tol(after.pos.x, before.pos.x, scale) && tol(after.pos.y, before.pos.y, scale), "{:?} {:?}", before, after);
        prop_assert!(tol(after.scale.x, before.scale.x, 1.0) && tol(after.scale.y, before.scale.y, 1.0));
        prop_assert!(tol(after.rot, before.rot, 1.0));
    }
}
