//! Tier 1 for `render_item()` and `render_empty_item_transition()` (#7313)
//! through the safe core. The model is the item (its texrender and format,
//! user visibility, show and hide transitions present and running, the
//! plan's trigger fields, output scale and draw transform), its source
//! (colour space and size) and the graphics state the draw touches (the
//! debug marker, the texrender being drawn into, the matrix stack and
//! linear sRGB). Every call is logged in order, and the model checks that
//! the child renders run inside the marker, into the texrender only between
//! its begin and end, and that the marker, the matrix stack and linear sRGB
//! are left as they were found. The real pixels stay Tier 2
//! (test_scene_item_render.c) and Tier 3.

use obs_graphics::matrix4::Matrix4;
use obs_graphics::vec4::Vec4;
use obs_scene::render_plan::{Child, Effect, Technique, Triggers};
use obs_scene::scene_item_render::{ItemRender, effect_id, item_render, technique_id};
use obs_scene::scene_item_texture::Plan as TexturePlan;
use proptest::prelude::*;

/// `enum gs_color_space`.
const CS_SRGB: i32 = 0;
const CS_SRGB_16F: i32 = 1;
const CS_709_EXTENDED: i32 = 2;
const CS_709_SCRGB: i32 = 3;
/// `enum gs_color_format`: `GS_RGBA` and `GS_RGBA16F`.
const GS_RGBA: i32 = 3;
const GS_RGBA16F: i32 = 10;

#[derive(Clone, Debug, PartialEq)]
enum Call {
    MarkerBegin,
    MarkerEnd,
    CurrentSpace,
    SourceSpace(i32),
    Format(i32),
    TexrenderFormat,
    Active(Child),
    Destroy,
    Create(i32),
    Width,
    Height,
    Begin(u32, u32, i32),
    Clear([u32; 4]),
    Ortho([u32; 6]),
    Scale([u32; 3]),
    Translate([u32; 3]),
    SetSize(Child, u32, u32),
    Render(Child),
    Centered(bool),
    End,
    Linear(bool),
    Push,
    Mul,
    Backdrop([u32; 2]),
    Pop,
    Texture(TexturePlan),
}

fn bits<const N: usize>(v: [f32; N]) -> [u32; N] {
    v.map(f32::to_bits)
}

#[derive(Clone, Debug)]
struct Model {
    current_space: i32,
    source_space: i32,
    /// The texrender there, by its format.
    texrender: Option<i32>,
    /// A create gives a texrender.
    create_ok: bool,
    begin_ok: bool,
    user_visible: bool,
    show: Option<bool>,
    hide: Option<bool>,
    triggers: Triggers,
    scale: (f32, f32),
    sdr_white_level: f32,
    transform: Matrix4,
    /// Width and height, read in turn; each read after the first adds
    /// `drift`, so a value read once and reused shows.
    size: (u32, u32),
    drift: u32,
    reads: u32,
    linear: bool,
    marker: usize,
    matrix: usize,
    in_texrender: bool,
    backdrop: bool,
    log: Vec<Call>,
}

fn identity() -> Matrix4 {
    Matrix4 {
        x: Vec4::new(1.0, 0.0, 0.0, 0.0),
        y: Vec4::new(0.0, 1.0, 0.0, 0.0),
        z: Vec4::new(0.0, 0.0, 1.0, 0.0),
        t: Vec4::new(0.0, 0.0, 0.0, 1.0),
    }
}

fn translated(x: f32, y: f32) -> Matrix4 {
    let mut m = identity();
    m.t.x = x;
    m.t.y = y;
    m
}

impl Model {
    fn new() -> Self {
        Self {
            current_space: CS_SRGB,
            source_space: CS_SRGB,
            texrender: None,
            create_ok: true,
            begin_ok: true,
            user_visible: true,
            show: None,
            hide: None,
            triggers: Triggers::default(),
            scale: (1.0, 1.0),
            sdr_white_level: 300.0,
            transform: translated(10.0, 20.0),
            size: (64, 32),
            drift: 0,
            reads: 0,
            linear: false,
            marker: 0,
            matrix: 0,
            in_texrender: false,
            backdrop: false,
            log: Vec::new(),
        }
    }

    fn cropped(mut self, left: i32, top: i32, right: i32, bottom: i32) -> Self {
        self.triggers.crop_left = left;
        self.triggers.crop_top = top;
        self.triggers.crop_right = right;
        self.triggers.crop_bottom = bottom;
        self
    }

    fn in_marker(&self, what: &str) {
        assert_eq!(self.marker, 1, "{what} outside the debug marker");
    }

    fn transition(&self, which: Child) -> Option<bool> {
        match which {
            Child::Show => self.show,
            Child::Hide => self.hide,
            Child::Source => panic!("the source is not a transition"),
        }
    }

    fn read(&mut self, v: u32) -> u32 {
        let r = v + self.reads * self.drift;
        self.reads += 1;
        r
    }
}

impl ItemRender for Model {
    fn marker_begin(&mut self) {
        assert_eq!(self.marker, 0);
        self.marker += 1;
        self.log.push(Call::MarkerBegin);
    }

    fn marker_end(&mut self) {
        self.in_marker("marker end");
        assert!(!self.in_texrender, "marker closed inside the texrender");
        assert_eq!(self.matrix, 0, "marker closed with the matrix pushed");
        self.marker -= 1;
        self.log.push(Call::MarkerEnd);
    }

    fn current_space(&mut self) -> i32 {
        self.in_marker("current space");
        self.log.push(Call::CurrentSpace);
        self.current_space
    }

    fn source_space(&mut self, current_space: i32) -> i32 {
        self.log.push(Call::SourceSpace(current_space));
        self.source_space
    }

    fn format_from_space(&mut self, space: i32) -> i32 {
        self.log.push(Call::Format(space));
        if space == CS_SRGB {
            GS_RGBA
        } else {
            GS_RGBA16F
        }
    }

    fn has_texrender(&mut self) -> bool {
        self.texrender.is_some()
    }

    fn texrender_format(&mut self) -> i32 {
        self.log.push(Call::TexrenderFormat);
        self.texrender.expect("format of no texrender")
    }

    fn user_visible(&mut self) -> bool {
        self.user_visible
    }

    fn transition_active(&mut self, which: Child) -> bool {
        self.log.push(Call::Active(which));
        self.transition(which).unwrap_or(false)
    }

    fn triggers(&mut self) -> Triggers {
        self.triggers
    }

    fn output_scale(&mut self) -> (f32, f32) {
        self.scale
    }

    fn sdr_white_level(&mut self) -> f32 {
        self.sdr_white_level
    }

    fn draw_transform(&mut self) -> Matrix4 {
        self.transform
    }

    fn texrender_destroy(&mut self) {
        assert!(self.texrender.is_some(), "destroy of no texrender");
        self.texrender = None;
        self.log.push(Call::Destroy);
    }

    fn texrender_create(&mut self, format: i32) {
        assert!(self.texrender.is_none(), "create over a texrender");
        self.texrender = self.create_ok.then_some(format);
        self.log.push(Call::Create(format));
    }

    fn width(&mut self) -> u32 {
        self.log.push(Call::Width);
        let w = self.size.0;
        self.read(w)
    }

    fn height(&mut self) -> u32 {
        self.log.push(Call::Height);
        let h = self.size.1;
        self.read(h)
    }

    fn has_transition(&mut self, which: Child) -> bool {
        self.transition(which).is_some()
    }

    fn texrender_begin(&mut self, cx: u32, cy: u32, space: i32) -> bool {
        assert!(self.texrender.is_some(), "begin of no texrender");
        self.log.push(Call::Begin(cx, cy, space));
        self.in_texrender = self.begin_ok;
        self.begin_ok
    }

    fn clear(&mut self, r: f32, g: f32, b: f32, a: f32) {
        assert!(self.in_texrender, "clear outside the texrender");
        self.log.push(Call::Clear(bits([r, g, b, a])));
    }

    fn ortho(&mut self, left: f32, right: f32, top: f32, bottom: f32, znear: f32, zfar: f32) {
        assert!(self.in_texrender, "ortho outside the texrender");
        self.log
            .push(Call::Ortho(bits([left, right, top, bottom, znear, zfar])));
    }

    fn scale(&mut self, x: f32, y: f32, z: f32) {
        assert!(self.in_texrender, "scale outside the texrender");
        self.log.push(Call::Scale(bits([x, y, z])));
    }

    fn translate(&mut self, x: f32, y: f32, z: f32) {
        assert!(self.in_texrender, "translate outside the texrender");
        self.log.push(Call::Translate(bits([x, y, z])));
    }

    fn transition_set_size(&mut self, which: Child, cx: u32, cy: u32) {
        assert!(self.transition(which).is_some(), "size of no transition");
        self.log.push(Call::SetSize(which, cx, cy));
    }

    fn video_render(&mut self, which: Child) {
        self.in_marker("render");
        if which != Child::Source {
            assert!(self.transition(which).is_some(), "render of no transition");
        }
        self.log.push(Call::Render(which));
    }

    fn set_texcoords_centered(&mut self, centered: bool) {
        self.log.push(Call::Centered(centered));
    }

    fn texrender_end(&mut self) {
        assert!(self.in_texrender, "end of no begun texrender");
        self.in_texrender = false;
        self.log.push(Call::End);
    }

    fn set_linear_srgb(&mut self, linear_srgb: bool) -> bool {
        assert!(!self.in_texrender);
        let previous = self.linear;
        self.linear = linear_srgb;
        self.log.push(Call::Linear(linear_srgb));
        previous
    }

    fn matrix_push(&mut self) {
        self.matrix += 1;
        self.log.push(Call::Push);
    }

    fn matrix_mul_draw_transform(&mut self) {
        assert_eq!(self.matrix, 1, "multiplied with the matrix not pushed");
        self.log.push(Call::Mul);
    }

    fn wants_backdrop(&self) -> bool {
        self.backdrop
    }

    fn draw_backdrop(&mut self, x: f32, y: f32) {
        assert!(self.backdrop);
        assert_eq!(self.matrix, 1);
        assert!(!self.in_texrender);
        self.log.push(Call::Backdrop(bits([x, y])));
    }

    fn matrix_pop(&mut self) {
        assert_eq!(self.matrix, 1, "pop with nothing pushed");
        self.matrix -= 1;
        self.log.push(Call::Pop);
    }

    fn draw_texture(&mut self, plan: &TexturePlan) {
        assert!(self.texrender.is_some(), "texture of no texrender");
        assert_eq!(self.matrix, 1, "texture drawn with the matrix not pushed");
        self.log.push(Call::Texture(*plan));
    }
}

/// Runs the draw and checks what it leaves behind.
fn run(model: &mut Model) -> Vec<Call> {
    let linear = model.linear;
    item_render(model);
    assert_eq!(model.marker, 0, "marker left open");
    assert_eq!(model.matrix, 0, "matrix left pushed");
    assert!(!model.in_texrender, "texrender left begun");
    assert_eq!(model.linear, linear, "linear sRGB not restored");
    model.log.clone()
}

/// The calls before the plan, for a visible item without a texrender in
/// sRGB.
fn head(visible: bool) -> Vec<Call> {
    vec![
        Call::MarkerBegin,
        Call::CurrentSpace,
        Call::SourceSpace(CS_SRGB),
        Call::Format(CS_SRGB),
        Call::Active(if visible { Child::Show } else { Child::Hide }),
    ]
}

const PLAIN_TEXTURE: TexturePlan = TexturePlan {
    effect: 0,
    point_sampler: false,
    base_dimension: false,
    technique: 0,
    multiplier: 1.0,
    blend_row: 0,
};

#[test]
fn direct_item_draws_its_source_under_its_transform() {
    let mut m = Model::new();
    let mut want = head(true);
    want.extend([
        Call::Linear(true),
        Call::Push,
        Call::Mul,
        Call::Centered(true),
        Call::Render(Child::Source),
        Call::Centered(false),
        Call::Pop,
        Call::Linear(false),
        Call::MarkerEnd,
    ]);
    assert_eq!(run(&mut m), want);
}

#[test]
fn direct_item_off_the_pixel_grid_is_not_centred() {
    let mut m = Model::new();
    m.transform = translated(10.5, 20.0);
    let log = run(&mut m);
    assert!(log.contains(&Call::Centered(false)));
    assert!(!log.contains(&Call::Centered(true)));
}

#[test]
fn cropped_item_renders_into_its_texrender_then_draws_it() {
    let mut m = Model::new().cropped(16, 8, 0, 0);
    let mut want = head(true);
    want.extend([
        Call::Create(GS_RGBA),
        Call::Width,
        Call::Height,
        Call::Begin(48, 24, CS_SRGB),
        Call::Clear(bits([0.0, 0.0, 0.0, 0.0])),
        Call::Ortho(bits([0.0, 64.0, 0.0, 32.0, -100.0, 100.0])),
        Call::Scale(bits([64.0 / 48.0, 32.0 / 24.0, 1.0])),
        Call::Translate(bits([-16.0, -8.0, 0.0])),
        Call::Centered(true),
        Call::Render(Child::Source),
        Call::Centered(false),
        Call::End,
        Call::Linear(true),
        Call::Push,
        Call::Mul,
        Call::Texture(PLAIN_TEXTURE),
        Call::Pop,
        Call::Linear(false),
        Call::MarkerEnd,
    ]);
    assert_eq!(run(&mut m), want);
    assert_eq!(m.texrender, Some(GS_RGBA));
}

#[test]
fn kept_texrender_is_asked_its_format_and_reused() {
    let mut m = Model::new().cropped(1, 0, 0, 0);
    m.texrender = Some(GS_RGBA);
    let log = run(&mut m);
    assert_eq!(log[4], Call::TexrenderFormat);
    assert!(!log.contains(&Call::Destroy));
    assert!(!log.iter().any(|c| matches!(c, Call::Create(_))));
    assert!(log.contains(&Call::End));
}

#[test]
fn texrender_recreated_when_the_source_format_changes() {
    let mut m = Model::new().cropped(1, 0, 0, 0);
    m.texrender = Some(GS_RGBA);
    m.source_space = CS_709_EXTENDED;
    let log = run(&mut m);
    let at = log.iter().position(|c| *c == Call::Destroy).unwrap();
    assert_eq!(log[at + 1], Call::Create(GS_RGBA16F));
    assert!(log.contains(&Call::Begin(63, 32, CS_709_EXTENDED)));
    assert_eq!(m.texrender, Some(GS_RGBA16F));
}

#[test]
fn texrender_not_wanted_is_destroyed_and_the_source_drawn_directly() {
    let mut m = Model::new();
    m.texrender = Some(GS_RGBA);
    let log = run(&mut m);
    assert!(log.contains(&Call::Destroy));
    // Its format is asked whenever there is one, wanted or not.
    assert!(log.contains(&Call::TexrenderFormat));
    assert!(!log.iter().any(|c| matches!(c, Call::Texture(_))));
    assert!(log.contains(&Call::Centered(true)));
    assert_eq!(m.texrender, None);
}

#[test]
fn darken_clears_white() {
    let mut m = Model::new();
    m.triggers.blend_type = 6;
    let log = run(&mut m);
    assert!(log.contains(&Call::Clear(bits([1.0, 1.0, 1.0, 1.0]))));
    let Some(Call::Texture(plan)) = log.iter().find(|c| matches!(c, Call::Texture(_))) else {
        panic!("no texture draw: {log:?}");
    };
    assert_eq!(plan.blend_row, 6);
}

#[test]
fn srgb_off_draws_the_texture_without_linear_srgb() {
    let mut m = Model::new();
    m.triggers.blend_method = 1;
    m.linear = true;
    let log = run(&mut m);
    assert!(log.contains(&Call::Linear(false)));
    assert_eq!(log[log.len() - 2], Call::Linear(true));
}

#[test]
fn visible_item_draws_its_running_show_transition_directly() {
    let mut m = Model::new();
    m.show = Some(true);
    m.hide = Some(true);
    m.drift = 1;
    let mut want = head(true);
    want.extend([
        Call::Linear(true),
        Call::Push,
        Call::Mul,
        Call::Width,
        Call::Height,
        Call::SetSize(Child::Show, 64, 33),
        Call::Render(Child::Show),
        Call::Pop,
        Call::Linear(false),
        Call::MarkerEnd,
    ]);
    assert_eq!(run(&mut m), want);
}

#[test]
fn hidden_item_draws_its_running_hide_transition_through_the_texrender() {
    let mut m = Model::new().cropped(0, 0, 4, 0);
    m.user_visible = false;
    m.show = Some(true);
    m.hide = Some(true);
    m.drift = 1;
    let log = run(&mut m);
    assert_eq!(log[4], Call::Active(Child::Hide));
    assert!(!log.contains(&Call::Active(Child::Show)));
    // Sized from the third and fourth reads, after the two of the texrender
    // size.
    let begin = log.iter().position(|c| *c == Call::Begin(60, 33, CS_SRGB));
    assert!(begin.is_some(), "{log:?}");
    let at = log
        .iter()
        .position(|c| *c == Call::Render(Child::Hide))
        .unwrap();
    assert_eq!(log[at - 1], Call::SetSize(Child::Hide, 66, 35));
    assert_eq!(log[at - 2], Call::Height);
    assert_eq!(log[at - 3], Call::Width);
    assert_eq!(log[at + 1], Call::End);
    assert!(log.contains(&Call::Texture(PLAIN_TEXTURE)));
}

#[test]
fn stopped_transitions_draw_the_source() {
    for visible in [true, false] {
        let mut m = Model::new();
        m.user_visible = visible;
        m.show = Some(false);
        m.hide = Some(false);
        let log = run(&mut m);
        assert!(log.contains(&Call::Render(Child::Source)), "{log:?}");
    }
}

#[test]
fn empty_source_renders_only_the_running_transition_at_size_zero() {
    let mut m = Model::new().cropped(4, 0, 0, 0);
    m.user_visible = false;
    m.hide = Some(true);
    m.size = (0, 32);
    let mut want = head(false);
    want.extend([
        Call::Create(GS_RGBA),
        Call::Width,
        Call::Height,
        Call::SetSize(Child::Hide, 0, 0),
        Call::Render(Child::Hide),
        Call::MarkerEnd,
    ]);
    assert_eq!(run(&mut m), want);
}

#[test]
fn empty_source_without_a_running_transition_renders_nothing() {
    let mut m = Model::new().cropped(4, 0, 0, 0);
    m.size = (64, 0);
    let mut want = head(true);
    want.extend([
        Call::Create(GS_RGBA),
        Call::Width,
        Call::Height,
        Call::MarkerEnd,
    ]);
    assert_eq!(run(&mut m), want);
}

#[test]
fn cropped_to_nothing_skips_the_texrender_render_but_draws_it() {
    let mut m = Model::new().cropped(32, 0, 32, 0);
    let log = run(&mut m);
    assert!(!log.iter().any(|c| matches!(c, Call::Begin(..))));
    assert!(log.contains(&Call::Texture(PLAIN_TEXTURE)));
}

#[test]
fn failed_begin_still_draws_the_texture() {
    let mut m = Model::new().cropped(1, 0, 0, 0);
    m.begin_ok = false;
    let log = run(&mut m);
    assert!(log.contains(&Call::Begin(63, 32, CS_SRGB)));
    assert!(!log.contains(&Call::End));
    assert!(!log.iter().any(|c| matches!(c, Call::Clear(_))));
    assert!(log.contains(&Call::Texture(PLAIN_TEXTURE)));
}

#[test]
fn failed_create_draws_directly_centred_from_the_transform() {
    let mut m = Model::new().cropped(1, 0, 0, 0);
    m.create_ok = false;
    let log = run(&mut m);
    assert!(log.contains(&Call::Create(GS_RGBA)));
    assert!(
        !log.iter()
            .any(|c| matches!(c, Call::Width | Call::Begin(..)))
    );
    // The plan wanted a texrender (its own centring is false); the draw
    // transform decides.
    assert!(log.contains(&Call::Centered(true)));
    assert!(log.contains(&Call::Linear(true)));
}

#[test]
fn texture_plan_carries_the_effect_technique_and_multiplier() {
    let mut m = Model::new();
    m.triggers.scale_filter = 2;
    m.scale = (2.0, 2.0);
    m.current_space = CS_709_SCRGB;
    m.source_space = CS_SRGB_16F;
    m.sdr_white_level = 200.0;
    let log = run(&mut m);
    assert!(log.contains(&Call::SourceSpace(CS_709_SCRGB)));
    assert!(log.contains(&Call::Begin(64, 32, CS_SRGB_16F)));
    let Some(Call::Texture(plan)) = log.iter().find(|c| matches!(c, Call::Texture(_))) else {
        panic!("no texture draw: {log:?}");
    };
    assert_eq!(
        *plan,
        TexturePlan {
            effect: 2,
            point_sampler: false,
            base_dimension: true,
            technique: 1,
            multiplier: 200.0 / 80.0,
            blend_row: 0,
        }
    );
}

#[test]
fn effect_and_technique_ids_follow_the_header() {
    let effects = [
        Effect::Default,
        Effect::BilinearLowres,
        Effect::Bicubic,
        Effect::Lanczos,
        Effect::Area,
    ];
    for (i, e) in effects.into_iter().enumerate() {
        assert_eq!(effect_id(e), i as i32);
    }
    let techs = [
        Technique::Draw,
        Technique::DrawMultiply,
        Technique::DrawTonemap,
        Technique::DrawMultiplyTonemap,
        Technique::DrawUpscale,
        Technique::DrawUpscaleMultiply,
        Technique::DrawUpscaleTonemap,
        Technique::DrawUpscaleMultiplyTonemap,
    ];
    for (i, t) in techs.into_iter().enumerate() {
        assert_eq!(technique_id(t), i as i32);
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, ..ProptestConfig::default() })]
    /// Any item: the state is restored, at most one child renders and the
    /// texture is drawn only with a texrender.
    #[test]
    fn any_item_leaves_the_state_as_it_found_it(
        crop in prop::array::uniform4(-2i32..40),
        blend_type in -1i32..8,
        blend_method in 0i32..3,
        scale_filter in 0i32..6,
        texrender in prop::option::of(prop_oneof![Just(GS_RGBA), Just(GS_RGBA16F)]),
        source_space in 0i32..4,
        create_ok: bool,
        begin_ok: bool,
        user_visible: bool,
        show in prop::option::of(any::<bool>()),
        hide in prop::option::of(any::<bool>()),
        size in (0u32..80, 0u32..80),
        linear: bool,
    ) {
        let mut m = Model::new().cropped(crop[0], crop[1], crop[2], crop[3]);
        m.triggers.blend_type = blend_type;
        m.triggers.blend_method = blend_method;
        m.triggers.scale_filter = scale_filter;
        m.texrender = texrender;
        m.source_space = source_space;
        m.create_ok = create_ok;
        m.begin_ok = begin_ok;
        m.user_visible = user_visible;
        m.show = show;
        m.hide = hide;
        m.size = size;
        m.linear = linear;
        let log = run(&mut m);
        let renders = log.iter().filter(|c| matches!(c, Call::Render(_))).count();
        prop_assert!(renders <= 1, "{:?}", log);
        let asked_show = log.contains(&Call::Active(Child::Show));
        let asked_hide = log.contains(&Call::Active(Child::Hide));
        prop_assert!(asked_show == user_visible && asked_hide == !user_visible);
        if log.iter().any(|c| matches!(c, Call::Texture(_))) {
            prop_assert!(m.texrender.is_some());
        }
    }
}

#[test]
fn backdrop_precedes_each_placement_even_with_cached_foreground() {
    let mut m = Model::new();
    m.backdrop = true;
    let direct = run(&mut m);
    assert!(direct.windows(3).any(|w| w
        == [
            Call::Mul,
            Call::Backdrop(bits([0.0, 0.0])),
            Call::Centered(true)
        ]));
    m = m.cropped(10, 3, 0, 0);
    m.triggers.bounds_crop_top = 2;
    m.begin_ok = false;
    m.log.clear();
    let cropped = run(&mut m);
    assert!(cropped.windows(3).any(|w| w
        == [
            Call::Mul,
            Call::Backdrop(bits([10.0, 5.0])),
            Call::Texture(PLAIN_TEXTURE)
        ]));
}

#[test]
fn unsupported_backdrops_preserve_foreground_calls() {
    for mut m in [
        Model {
            show: Some(true),
            ..Model::new()
        },
        Model {
            current_space: CS_709_EXTENDED,
            ..Model::new()
        },
        Model {
            source_space: CS_709_SCRGB,
            ..Model::new()
        },
        Model {
            triggers: Triggers {
                blend_type: 1,
                ..Triggers::default()
            },
            ..Model::new()
        },
    ] {
        let expected = run(&mut m.clone());
        m.backdrop = true;
        assert_eq!(run(&mut m), expected);
    }
}
