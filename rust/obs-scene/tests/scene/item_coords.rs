//! Tier 1 mirrors test_scene_item_coords.c through the safe core. The model is
//! one item: its group and nested-scene flags, whether its parent is a group,
//! its scale and `scale_ref` height, and the canvas size the dimension read
//! answers. Every read is recorded, so the order, the reads each branch skips
//! (no dimension read for a kept scale, no flag read on the `_from_` side) and
//! where the input vector is read are pinned too. The real items, scenes and
//! canvases stay Tier 2 and Tier 3.
use obs_graphics::vec2::Vec2;
use obs_scene::item_coords::{
    ItemCoords, item_canvas_scale, item_relative_scale, pos_from_absolute, pos_to_absolute,
    size_from_absolute, size_to_absolute,
};
use proptest::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Dimensions,
    IsGroup,
    IsScene,
    ParentIsGroup,
    Scale,
    ScaleRefY,
    Input,
}
use Call::*;

#[derive(Clone, Debug)]
struct Model {
    is_group: bool,
    is_scene: bool,
    parent_is_group: bool,
    scale: Vec2,
    scale_ref_y: f32,
    canvas: (f32, f32),
    calls: Vec<Call>,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            is_group: false,
            is_scene: false,
            parent_is_group: false,
            scale: Vec2::new(3.0, 3.0),
            scale_ref_y: 6.0,
            canvas: (8.0, 6.0),
            calls: Vec::new(),
        }
    }
}

impl ItemCoords for Model {
    type Item = ();

    fn dimensions(&mut self, _item: ()) -> (f32, f32) {
        self.calls.push(Dimensions);
        self.canvas
    }

    fn is_group(&mut self, _item: ()) -> bool {
        self.calls.push(IsGroup);
        self.is_group
    }

    fn is_scene(&mut self, _item: ()) -> bool {
        self.calls.push(IsScene);
        self.is_scene
    }

    fn parent_is_group(&mut self, _item: ()) -> bool {
        self.calls.push(ParentIsGroup);
        self.parent_is_group
    }

    fn scale(&mut self, _item: ()) -> Vec2 {
        self.calls.push(Scale);
        self.scale
    }

    fn scale_ref_y(&mut self, _item: ()) -> f32 {
        self.calls.push(ScaleRefY);
        self.scale_ref_y
    }
}

fn plain() -> Model {
    Model::default()
}

fn group_item() -> Model {
    Model {
        is_group: true,
        ..Model::default()
    }
}

fn group_child() -> Model {
    Model {
        parent_is_group: true,
        ..Model::default()
    }
}

fn nested_scene() -> Model {
    Model {
        is_scene: true,
        ..Model::default()
    }
}

/// A relative 0.25 on the 8x6 canvas, absolute: 4.75 x 3.75, 5 x 4 nudged.
const QUARTER: Vec2 = Vec2::new(0.25, 0.25);

#[test]
fn plain_item_nudges_to_absolute() {
    let mut m = plain();
    assert_eq!(pos_to_absolute(&mut m, (), || QUARTER), Vec2::new(5.0, 4.0));
    assert_eq!(m.calls, [Dimensions, IsGroup, ParentIsGroup]);
    m.calls.clear();
    assert_eq!(
        size_to_absolute(&mut m, (), || QUARTER),
        Vec2::new(1.0, 1.0)
    );
    assert_eq!(m.calls, [Dimensions, IsGroup, ParentIsGroup]);
}

#[test]
fn group_item_and_group_child_do_not_nudge() {
    for mut m in [group_item(), group_child()] {
        assert_eq!(
            pos_to_absolute(&mut m, (), || QUARTER),
            Vec2::new(4.75, 3.75)
        );
        assert_eq!(
            size_to_absolute(&mut m, (), || QUARTER),
            Vec2::new(0.75, 0.75)
        );
    }
}

#[test]
fn nested_scene_nudges() {
    let mut m = nested_scene();
    assert_eq!(pos_to_absolute(&mut m, (), || QUARTER), Vec2::new(5.0, 4.0));
    assert_eq!(
        size_to_absolute(&mut m, (), || QUARTER),
        Vec2::new(1.0, 1.0)
    );
}

#[test]
fn from_absolute_never_nudges_and_reads_no_flag() {
    for mut m in [plain(), group_item(), group_child(), nested_scene()] {
        m.canvas = (8.0, 12.0);
        // (2 * 10 - 8) / 12 and 2 * 9 / 12 - 1.
        assert_eq!(
            pos_from_absolute(&mut m, (), || Vec2::new(10.0, 9.0)),
            Vec2::new(1.0, 0.5)
        );
        assert_eq!(m.calls, [Dimensions]);
        m.calls.clear();
        assert_eq!(
            size_from_absolute(&mut m, (), || Vec2::new(3.0, 6.0)),
            Vec2::new(0.5, 1.0)
        );
        assert_eq!(m.calls, [Dimensions]);
    }
}

#[test]
fn size_reads_only_the_height() {
    let mut m = plain();
    m.canvas = (1000.0, 12.0);
    assert_eq!(
        size_from_absolute(&mut m, (), || Vec2::new(6.0, 3.0)),
        Vec2::new(1.0, 0.5)
    );
    m.canvas = (f32::NAN, 6.0);
    assert_eq!(
        size_to_absolute(&mut m, (), || QUARTER),
        Vec2::new(1.0, 1.0)
    );
}

#[test]
fn plain_item_and_group_child_rescale() {
    for mut m in [plain(), group_child()] {
        m.canvas = (8.0, 12.0);
        assert_eq!(item_canvas_scale(&mut m, ()), Vec2::new(6.0, 6.0));
        assert_eq!(m.calls, [IsGroup, IsScene, Dimensions, ScaleRefY, Scale]);
        m.calls.clear();
        assert_eq!(
            item_relative_scale(&mut m, (), || Vec2::new(4.0, 4.0)),
            Vec2::new(2.0, 2.0)
        );
        assert_eq!(m.calls, [IsGroup, IsScene, Dimensions, ScaleRefY]);
    }
}

#[test]
fn group_item_and_nested_scene_keep_their_scale_with_no_dimension_read() {
    for mut m in [group_item(), nested_scene()] {
        m.canvas = (8.0, 12.0);
        assert_eq!(item_canvas_scale(&mut m, ()), Vec2::new(3.0, 3.0));
        assert_eq!(m.calls, [IsGroup, IsScene, Scale]);
        m.calls.clear();
        assert_eq!(
            item_relative_scale(&mut m, (), || Vec2::new(4.0, 4.0)),
            Vec2::new(4.0, 4.0)
        );
        assert_eq!(m.calls, [IsGroup, IsScene]);
    }
}

#[test]
fn the_input_is_read_last() {
    let calls = std::cell::RefCell::new(Vec::new());
    let read = |v: Vec2| {
        let calls = &calls;
        move || {
            calls.borrow_mut().push(Input);
            v
        }
    };
    let merged = |m: &Model| {
        let mut all = m.calls.clone();
        all.extend(calls.borrow_mut().drain(..));
        all
    };

    let mut m = plain();
    let _ = pos_to_absolute(&mut m, (), read(QUARTER));
    assert_eq!(merged(&m), [Dimensions, IsGroup, ParentIsGroup, Input]);
    let mut m = plain();
    let _ = pos_from_absolute(&mut m, (), read(QUARTER));
    assert_eq!(merged(&m), [Dimensions, Input]);
    let mut m = plain();
    let _ = item_relative_scale(&mut m, (), read(QUARTER));
    assert_eq!(merged(&m), [IsGroup, IsScene, Dimensions, ScaleRefY, Input]);
    let mut m = group_item();
    let _ = item_relative_scale(&mut m, (), read(QUARTER));
    assert_eq!(merged(&m), [IsGroup, IsScene, Input]);
}

#[test]
fn zero_canvas_follows_the_float_math() {
    // A 0x0 canvas (no main mix, #2253): the conversions divide by zero as
    // the C does.
    let mut m = plain();
    m.canvas = (0.0, 0.0);
    let p = pos_from_absolute(&mut m, (), || Vec2::new(1.0, 1.0));
    assert!(p.x.is_infinite() && p.y.is_infinite());
    let s = item_canvas_scale(&mut m, ());
    assert_eq!(s, Vec2::new(0.0, 0.0));
    let r = item_relative_scale(&mut m, (), || Vec2::new(1.0, 1.0));
    assert!(r.x.is_infinite());
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    })]
    #[test]
    fn matches_the_composition(
        is_group: bool, is_scene: bool, parent_is_group: bool,
        sx in -1e3f32..1e3, sy in -1e3f32..1e3, ry in -1e3f32..1e3,
        cx in -1e4f32..1e4, cy in -1e4f32..1e4,
        vx in -1e3f32..1e3, vy in -1e3f32..1e3,
    ) {
        let model = Model {
            is_group, is_scene, parent_is_group,
            scale: Vec2::new(sx, sy), scale_ref_y: ry, canvas: (cx, cy),
            calls: Vec::new(),
        };
        let v = Vec2::new(vx, vy);
        let nudge = !is_group && !parent_is_group;
        let keep = is_group || is_scene;
        let bits = |a: Vec2| (a.x.to_bits(), a.y.to_bits());
        let c = obs_scene::coords::pos_to_absolute(v, cx, cy, nudge);
        prop_assert_eq!(bits(pos_to_absolute(&mut model.clone(), (), || v)), bits(c));
        let c = obs_scene::coords::pos_from_absolute(v, cx, cy);
        prop_assert_eq!(bits(pos_from_absolute(&mut model.clone(), (), || v)), bits(c));
        let c = obs_scene::coords::size_to_absolute(v, cy, nudge);
        prop_assert_eq!(bits(size_to_absolute(&mut model.clone(), (), || v)), bits(c));
        let c = obs_scene::coords::size_from_absolute(v, cy);
        prop_assert_eq!(bits(size_from_absolute(&mut model.clone(), (), || v)), bits(c));
        let scale = Vec2::new(sx, sy);
        let c = if keep { scale } else { obs_scene::coords::item_canvas_scale(scale, cy, ry) };
        prop_assert_eq!(bits(item_canvas_scale(&mut model.clone(), ())), bits(c));
        let c = if keep { v } else { obs_scene::coords::item_relative_scale(v, cy, ry) };
        prop_assert_eq!(bits(item_relative_scale(&mut model.clone(), (), || v)), bits(c));
    }
}
