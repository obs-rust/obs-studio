//! Tier 1 for `render_item_texture()` (#7308) through the safe core. The
//! model is the item's texrender texture (present or not, its size), the
//! `obs->video` effects (each with the parameters it has and a number of
//! technique passes) and the graphics state the draw touches (the debug
//! marker and the blend state stack). Every call is logged in order, and
//! the model checks that the draws run inside the marker with the blend
//! state pushed. The real effects and pixels stay Tier 2
//! (test_scene_item_texture.c) and Tier 3.

use core::ffi::CStr;
use obs_scene::scene_item_texture::{
    BlendRow, EffectSlot, ItemTexture, Plan, effect_slot, item_texture, technique_name,
};
use proptest::prelude::*;

#[derive(Clone, Debug, PartialEq)]
enum Call {
    Texture,
    MarkerBegin,
    MarkerEnd,
    Width,
    Height,
    Effect(EffectSlot),
    Param(&'static str),
    PointSampler(Option<&'static str>),
    Vec2(&'static str, u32, u32),
    Float(&'static str, u32),
    BlendPush,
    BlendRow(i32),
    BlendFunc(i32, i32, i32, i32),
    BlendOp(i32),
    Loop(&'static str),
    Draw,
    BlendPop,
}

struct Model {
    texture: Option<(u32, u32)>,
    /// The parameters every effect has.
    params: Vec<&'static str>,
    row: BlendRow,
    passes_left: usize,
    marker: usize,
    blend_depth: usize,
    log: Vec<Call>,
}

const ROW: BlendRow = BlendRow {
    src_color: 1,
    dst_color: 5,
    src_alpha: 8,
    dst_alpha: 9,
    op: 3,
};

impl Model {
    fn new(texture: Option<(u32, u32)>, params: &[&'static str], passes: usize) -> Self {
        Self {
            texture,
            params: params.to_vec(),
            row: ROW,
            passes_left: passes,
            marker: 0,
            blend_depth: 0,
            log: Vec::new(),
        }
    }

    fn in_marker(&self, what: &str) {
        assert_eq!(self.marker, 1, "{what} outside the debug marker");
    }
}

fn name(n: &'static CStr) -> &'static str {
    n.to_str().unwrap()
}

impl ItemTexture for Model {
    type Texture = (u32, u32);
    type Effect = EffectSlot;
    type Param = &'static str;

    fn texture(&mut self) -> Option<(u32, u32)> {
        assert_eq!(self.marker, 0, "texture read inside the marker");
        self.log.push(Call::Texture);
        self.texture
    }

    fn marker_begin(&mut self) {
        self.marker += 1;
        self.log.push(Call::MarkerBegin);
    }

    fn marker_end(&mut self) {
        self.in_marker("marker end");
        assert_eq!(
            self.blend_depth, 0,
            "marker closed with the blend state pushed"
        );
        self.marker -= 1;
        self.log.push(Call::MarkerEnd);
    }

    fn width(&mut self, tex: (u32, u32)) -> u32 {
        self.in_marker("width");
        self.log.push(Call::Width);
        tex.0
    }

    fn height(&mut self, tex: (u32, u32)) -> u32 {
        self.in_marker("height");
        self.log.push(Call::Height);
        tex.1
    }

    fn effect(&mut self, slot: EffectSlot) -> EffectSlot {
        self.in_marker("effect");
        self.log.push(Call::Effect(slot));
        slot
    }

    fn param(&mut self, _effect: EffectSlot, n: &'static CStr) -> Option<&'static str> {
        self.in_marker("param");
        let n = name(n);
        self.log.push(Call::Param(n));
        self.params.contains(&n).then_some(n)
    }

    fn set_point_sampler(&mut self, image: Option<&'static str>) {
        self.in_marker("point sampler");
        self.log.push(Call::PointSampler(image));
    }

    fn set_vec2(&mut self, param: &'static str, x: f32, y: f32) {
        self.in_marker("vec2");
        self.log.push(Call::Vec2(param, x.to_bits(), y.to_bits()));
    }

    fn set_float(&mut self, param: &'static str, value: f32) {
        self.in_marker("float");
        self.log.push(Call::Float(param, value.to_bits()));
    }

    fn blend_push(&mut self) {
        self.in_marker("blend push");
        self.blend_depth += 1;
        self.log.push(Call::BlendPush);
    }

    fn blend_row(&mut self, row: i32) -> BlendRow {
        self.log.push(Call::BlendRow(row));
        self.row
    }

    fn blend_function_separate(&mut self, a: i32, b: i32, c: i32, d: i32) {
        assert_eq!(
            self.blend_depth, 1,
            "blend function with the state not pushed"
        );
        self.log.push(Call::BlendFunc(a, b, c, d));
    }

    fn blend_op(&mut self, op: i32) {
        assert_eq!(self.blend_depth, 1, "blend op with the state not pushed");
        self.log.push(Call::BlendOp(op));
    }

    fn effect_loop(&mut self, _effect: EffectSlot, technique: &'static CStr) -> bool {
        assert_eq!(self.blend_depth, 1, "effect loop with the state not pushed");
        self.log.push(Call::Loop(name(technique)));
        if self.passes_left == 0 {
            return false;
        }
        self.passes_left -= 1;
        true
    }

    fn draw(&mut self, tex: (u32, u32)) {
        assert_eq!(Some(tex), self.texture);
        assert_eq!(self.blend_depth, 1, "draw with the blend state not pushed");
        self.log.push(Call::Draw);
    }

    fn blend_pop(&mut self) {
        assert_eq!(self.blend_depth, 1, "blend pop with nothing pushed");
        self.blend_depth -= 1;
        self.log.push(Call::BlendPop);
    }
}

const PLAIN: Plan = Plan {
    effect: 0,
    point_sampler: false,
    base_dimension: false,
    technique: 0,
    multiplier: 1.0,
    blend_row: 0,
};

fn run(model: &mut Model, plan: &Plan) -> Vec<Call> {
    item_texture(model, plan);
    assert_eq!(model.marker, 0, "marker left open");
    assert_eq!(model.blend_depth, 0, "blend state left pushed");
    model.log.clone()
}

/// The tail every draw ends with, after the multiplier: the blend state,
/// the row and `passes` draws of `tech`.
fn tail(row: i32, tech: &'static str, passes: usize) -> Vec<Call> {
    let mut v = vec![
        Call::BlendPush,
        Call::BlendRow(row),
        Call::BlendFunc(ROW.src_color, ROW.dst_color, ROW.src_alpha, ROW.dst_alpha),
        Call::BlendOp(ROW.op),
    ];
    for _ in 0..passes {
        v.push(Call::Loop(tech));
        v.push(Call::Draw);
    }
    v.push(Call::Loop(tech));
    v.push(Call::BlendPop);
    v.push(Call::MarkerEnd);
    v
}

#[test]
fn no_texture_draws_nothing() {
    let mut m = Model::new(None, &["image", "multiplier"], 1);
    let plan = Plan {
        point_sampler: true,
        base_dimension: true,
        ..PLAIN
    };
    assert_eq!(run(&mut m, &plan), vec![Call::Texture]);
}

#[test]
fn plain_draw_order() {
    let mut m = Model::new(Some((64, 32)), &[], 1);
    let mut want = vec![
        Call::Texture,
        Call::MarkerBegin,
        Call::Width,
        Call::Height,
        Call::Effect(EffectSlot::Default),
        Call::Param("multiplier"),
    ];
    want.extend(tail(0, "Draw", 1));
    assert_eq!(run(&mut m, &PLAIN), want);
}

#[test]
fn multiplier_set_only_when_the_effect_has_it() {
    let plan = Plan {
        multiplier: 3.75,
        ..PLAIN
    };
    let mut m = Model::new(Some((8, 8)), &["multiplier"], 1);
    let log = run(&mut m, &plan);
    assert_eq!(log[5], Call::Param("multiplier"));
    assert_eq!(log[6], Call::Float("multiplier", 3.75f32.to_bits()));
    assert_eq!(log[7], Call::BlendPush);

    let mut m = Model::new(Some((8, 8)), &[], 1);
    let log = run(&mut m, &plan);
    assert!(!log.iter().any(|c| matches!(c, Call::Float(..))));
}

#[test]
fn point_sampler_asks_for_image_and_sets_it_even_when_missing() {
    let plan = Plan {
        point_sampler: true,
        ..PLAIN
    };
    let mut m = Model::new(Some((8, 8)), &["image"], 1);
    let log = run(&mut m, &plan);
    assert_eq!(
        &log[4..7],
        &[
            Call::Effect(EffectSlot::Default),
            Call::Param("image"),
            Call::PointSampler(Some("image")),
        ]
    );

    let mut m = Model::new(Some((8, 8)), &[], 1);
    let log = run(&mut m, &plan);
    assert_eq!(
        &log[5..7],
        &[Call::Param("image"), Call::PointSampler(None)]
    );
}

#[test]
fn base_dimension_sets_size_and_reciprocal() {
    let plan = Plan {
        effect: 2,
        base_dimension: true,
        ..PLAIN
    };
    let mut m = Model::new(Some((64, 32)), &["base_dimension", "base_dimension_i"], 1);
    let log = run(&mut m, &plan);
    assert_eq!(
        &log[4..10],
        &[
            Call::Effect(EffectSlot::Bicubic),
            Call::Param("base_dimension"),
            Call::Vec2("base_dimension", 64f32.to_bits(), 32f32.to_bits()),
            Call::Param("base_dimension_i"),
            Call::Vec2(
                "base_dimension_i",
                (1.0f32 / 64.0).to_bits(),
                (1.0f32 / 32.0).to_bits()
            ),
            Call::Param("multiplier"),
        ]
    );
}

#[test]
fn base_dimension_each_only_when_present() {
    let plan = Plan {
        effect: 4,
        base_dimension: true,
        ..PLAIN
    };
    let mut m = Model::new(Some((10, 20)), &["base_dimension_i"], 1);
    let log = run(&mut m, &plan);
    assert_eq!(
        &log[5..9],
        &[
            Call::Param("base_dimension"),
            Call::Param("base_dimension_i"),
            Call::Vec2(
                "base_dimension_i",
                (1.0f32 / 10.0).to_bits(),
                (1.0f32 / 20.0).to_bits()
            ),
            Call::Param("multiplier"),
        ]
    );

    let mut m = Model::new(Some((10, 20)), &["base_dimension"], 1);
    let log = run(&mut m, &plan);
    assert_eq!(
        &log[5..9],
        &[
            Call::Param("base_dimension"),
            Call::Vec2("base_dimension", 10f32.to_bits(), 20f32.to_bits()),
            Call::Param("base_dimension_i"),
            Call::Param("multiplier"),
        ]
    );
}

/// A zero-sized texture gives the C's float division: +inf.
#[test]
fn zero_size_reciprocal_is_infinite() {
    let plan = Plan {
        effect: 3,
        base_dimension: true,
        ..PLAIN
    };
    let mut m = Model::new(Some((0, 7)), &["base_dimension_i"], 1);
    let log = run(&mut m, &plan);
    assert!(log.contains(&Call::Vec2(
        "base_dimension_i",
        f32::INFINITY.to_bits(),
        (1.0f32 / 7.0).to_bits()
    )));
}

/// Both flags (no plan sets them together, the core keeps the original's
/// order): the point sampler first.
#[test]
fn point_sampler_before_base_dimension() {
    let plan = Plan {
        point_sampler: true,
        base_dimension: true,
        ..PLAIN
    };
    let mut m = Model::new(Some((2, 2)), &[], 1);
    let log = run(&mut m, &plan);
    assert_eq!(
        &log[5..10],
        &[
            Call::Param("image"),
            Call::PointSampler(None),
            Call::Param("base_dimension"),
            Call::Param("base_dimension_i"),
            Call::Param("multiplier"),
        ]
    );
}

#[test]
fn draws_once_per_pass() {
    for passes in [0, 1, 3] {
        let mut m = Model::new(Some((4, 4)), &[], passes);
        let plan = Plan {
            technique: 5,
            blend_row: 6,
            ..PLAIN
        };
        let mut want = vec![
            Call::Texture,
            Call::MarkerBegin,
            Call::Width,
            Call::Height,
            Call::Effect(EffectSlot::Default),
            Call::Param("multiplier"),
        ];
        want.extend(tail(6, "DrawUpscaleMultiply", passes));
        assert_eq!(run(&mut m, &plan), want, "{passes} passes");
    }
}

#[test]
fn blend_row_arguments_in_order() {
    let mut m = Model::new(Some((4, 4)), &[], 1);
    m.row = BlendRow {
        src_color: 11,
        dst_color: 22,
        src_alpha: 33,
        dst_alpha: 44,
        op: 55,
    };
    let plan = Plan {
        blend_row: 3,
        ..PLAIN
    };
    let log = run(&mut m, &plan);
    assert!(log.contains(&Call::BlendRow(3)));
    assert!(log.contains(&Call::BlendFunc(11, 22, 33, 44)));
    assert!(log.contains(&Call::BlendOp(55)));
}

#[test]
fn render_effect_slots() {
    assert_eq!(effect_slot(0), EffectSlot::Default);
    assert_eq!(effect_slot(1), EffectSlot::BilinearLowres);
    assert_eq!(effect_slot(2), EffectSlot::Bicubic);
    assert_eq!(effect_slot(3), EffectSlot::Lanczos);
    assert_eq!(effect_slot(4), EffectSlot::Area);
    for outside in [-1, 5, 6, i32::MIN, i32::MAX] {
        assert_eq!(effect_slot(outside), EffectSlot::Default, "{outside}");
    }
}

#[test]
fn render_technique_names() {
    let want = [
        "Draw",
        "DrawMultiply",
        "DrawTonemap",
        "DrawMultiplyTonemap",
        "DrawUpscale",
        "DrawUpscaleMultiply",
        "DrawUpscaleTonemap",
        "DrawUpscaleMultiplyTonemap",
    ];
    for (id, n) in want.iter().enumerate() {
        assert_eq!(name(technique_name(id as i32)), *n);
    }
    for outside in [-1, 8, 9, i32::MIN, i32::MAX] {
        assert_eq!(name(technique_name(outside)), "Draw", "{outside}");
    }
}

#[test]
fn effect_and_technique_reach_the_calls() {
    let mut m = Model::new(Some((4, 4)), &[], 2);
    let plan = Plan {
        effect: 1,
        technique: 7,
        ..PLAIN
    };
    let log = run(&mut m, &plan);
    assert_eq!(log[4], Call::Effect(EffectSlot::BilinearLowres));
    assert_eq!(
        log.iter()
            .filter(|c| **c == Call::Loop("DrawUpscaleMultiplyTonemap"))
            .count(),
        3
    );
}

proptest! {
    #[test]
    fn any_plan_is_balanced(
        effect in any::<i32>(),
        point_sampler in any::<bool>(),
        base_dimension in any::<bool>(),
        technique in any::<i32>(),
        multiplier in any::<f32>(),
        blend_row in 0i32..7,
        size in (any::<u32>(), any::<u32>()),
        present in proptest::collection::vec(any::<bool>(), 4),
        passes in 0usize..4,
        has_texture in any::<bool>(),
    ) {
        let names = ["image", "base_dimension", "base_dimension_i", "multiplier"];
        let params: Vec<&'static str> =
            names.iter().zip(&present).filter(|(_, p)| **p).map(|(n, _)| *n).collect();
        let mut m = Model::new(has_texture.then_some(size), &params, passes);
        let plan = Plan { effect, point_sampler, base_dimension, technique, multiplier, blend_row };
        let log = run(&mut m, &plan);
        if !has_texture {
            prop_assert_eq!(log, vec![Call::Texture]);
            return Ok(());
        }
        prop_assert_eq!(log.iter().filter(|c| **c == Call::Draw).count(), passes);
        prop_assert_eq!(log[4].clone(), Call::Effect(effect_slot(effect)));
        let asks = |n| log.iter().filter(|c| **c == Call::Param(n)).count();
        prop_assert_eq!(asks("image"), usize::from(point_sampler));
        prop_assert_eq!(asks("base_dimension"), usize::from(base_dimension));
        prop_assert_eq!(asks("base_dimension_i"), usize::from(base_dimension));
        prop_assert_eq!(asks("multiplier"), 1);
        let floats = log.iter().filter(|c| matches!(c, Call::Float(..))).count();
        prop_assert_eq!(floats, usize::from(present[3]));
        prop_assert_eq!(log.last().cloned(), Some(Call::MarkerEnd));
    }
}
