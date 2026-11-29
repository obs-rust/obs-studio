//! Tier 1: `obs_source::async_render` over a recording model of an async
//! source and the graphics state: the first texture, `async_active`,
//! `async_textures_stale`, the profiler bracket, the source's colour space,
//! the default effect, the current space, linear sRGB, `async_linear_alpha`,
//! the SDR white level, the technique and param lookups, the passes,
//! `async_rotation`, `async_width` and `async_height`, the matrix and blend
//! stacks, the texrender, the framebuffer sRGB flag, the texture set,
//! `async_flip` and the sprite, one access at a time, mirroring the
//! `test_source_async_render_video` cases: drawn, flipped, rotated, inactive,
//! stale or without a texture, through the texrender, with and without
//! linear sRGB and non-linear alpha, and into scRGB and from HDR. The model
//! fails a test on a pop or end without its push or begin, and on a draw
//! outside the pass.
use obs_source::async_render::{
    GS_BLEND_INVSRCALPHA, GS_BLEND_ONE, GS_FLIP_V, Host, Param, RAD_PER_DEGREE, draw_texture,
    radians, render_async_video, rotate_async_video,
};
use obs_source::draw_plan::{GS_CS_709_EXTENDED, GS_CS_709_SCRGB, GS_CS_SRGB, Technique};
use std::cell::RefCell;

/// The effect, technique, params, textures, texrender and timer tokens.
const EFFECT: u32 = 10;
const TECH: u32 = 20;
const IMAGE: u32 = 30;
const MULTIPLIER: u32 = 31;
const TEX: u32 = 40;
const TR_TEX: u32 = 41;
const TR: u32 = 50;
const TIMER: u32 = 60;
const START_NS: u64 = 123_456;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Event {
    FirstTexture,
    Active,
    Stale,
    Begin,
    End(u64, u32),
    SourceSpace,
    DefaultEffect,
    ColorSpace,
    LinearSrgb,
    LinearAlpha,
    WhiteLevel,
    SetLinearSrgb(bool),
    Technique(u32, Technique),
    Param(u32, Param),
    SetFloat(u32, f32),
    TechBegin(u32),
    PassBegin(u32, usize),
    Rotation,
    MatrixPush,
    Width,
    Height,
    Translate(f32, f32, f32),
    Rotate(f32, f32, f32, f32),
    BlendPush,
    BlendFunction(i32, i32),
    Texrender,
    TexrenderTexture(u32),
    FbSrgb,
    EnableFbSrgb(bool),
    SetTextureSrgb(u32, u32),
    SetTexture(u32, u32),
    Flip,
    Draw(u32, u32, u32, u32),
    BlendPop,
    MatrixPop,
    PassEnd(u32),
    TechEnd(u32),
}

struct State {
    texture: Option<u32>,
    active: bool,
    stale: bool,
    source_space: i32,
    current_space: i32,
    linear_srgb: bool,
    linear_alpha: bool,
    white: f32,
    rotation: core::ffi::c_long,
    width: u32,
    height: u32,
    texrender: Option<u32>,
    texrender_texture: Option<u32>,
    fb_srgb: bool,
    flip: bool,
    matrix_depth: i32,
    blend_depth: i32,
    in_tech: bool,
    in_pass: bool,
    profiling: bool,
    events: Vec<Event>,
}

struct Model {
    s: RefCell<State>,
}

impl Model {
    /// An active, uploaded BGRA source of 4 x 3, sRGB into an sRGB target,
    /// linear sRGB off, with non-linear alpha, not turned, flipped or
    /// converted on the GPU.
    fn new() -> Self {
        Model {
            s: RefCell::new(State {
                texture: Some(TEX),
                active: true,
                stale: false,
                source_space: GS_CS_SRGB,
                current_space: GS_CS_SRGB,
                linear_srgb: false,
                linear_alpha: false,
                white: 300.0,
                rotation: 0,
                width: 4,
                height: 3,
                texrender: None,
                texrender_texture: Some(TR_TEX),
                fb_srgb: false,
                flip: false,
                matrix_depth: 0,
                blend_depth: 0,
                in_tech: false,
                in_pass: false,
                profiling: false,
                events: Vec::new(),
            }),
        }
    }
    fn with(self, f: impl FnOnce(&mut State)) -> Self {
        f(&mut self.s.borrow_mut());
        self
    }
    fn push(&self, event: Event) {
        self.s.borrow_mut().events.push(event);
    }
    fn events(&self) -> Vec<Event> {
        std::mem::take(&mut self.s.borrow_mut().events)
    }
    /// Every bracket closed.
    #[track_caller]
    fn balanced(&self) {
        let s = self.s.borrow();
        assert_eq!(s.matrix_depth, 0, "matrix stack");
        assert_eq!(s.blend_depth, 0, "blend stack");
        assert!(!s.in_tech && !s.in_pass && !s.profiling);
    }
}

impl Host for Model {
    type Source = ();
    type Effect = u32;
    type Technique = u32;
    type Param = u32;
    type Texture = u32;
    type Texrender = u32;
    type Timer = u32;
    fn first_texture(&self, (): ()) -> Option<u32> {
        self.push(Event::FirstTexture);
        self.s.borrow().texture
    }
    fn async_active(&self, (): ()) -> bool {
        self.push(Event::Active);
        self.s.borrow().active
    }
    fn async_textures_stale(&self, (): ()) -> bool {
        self.push(Event::Stale);
        self.s.borrow().stale
    }
    fn render_begin(&self) -> (u64, u32) {
        assert!(!self.s.borrow().profiling, "profiler begun twice");
        self.s.borrow_mut().profiling = true;
        self.push(Event::Begin);
        (START_NS, TIMER)
    }
    fn render_end(&self, (): (), start: u64, timer: u32) {
        assert!(self.s.borrow().profiling, "profiler ended without a begin");
        self.s.borrow_mut().profiling = false;
        self.push(Event::End(start, timer));
    }
    fn source_space(&self, (): ()) -> i32 {
        self.push(Event::SourceSpace);
        self.s.borrow().source_space
    }
    fn default_effect(&self) -> u32 {
        self.push(Event::DefaultEffect);
        EFFECT
    }
    fn color_space(&self) -> i32 {
        self.push(Event::ColorSpace);
        self.s.borrow().current_space
    }
    fn linear_srgb(&self) -> bool {
        self.push(Event::LinearSrgb);
        self.s.borrow().linear_srgb
    }
    fn async_linear_alpha(&self, (): ()) -> bool {
        self.push(Event::LinearAlpha);
        self.s.borrow().linear_alpha
    }
    fn sdr_white_level(&self) -> f32 {
        self.push(Event::WhiteLevel);
        self.s.borrow().white
    }
    fn set_linear_srgb(&self, linear_srgb: bool) -> bool {
        self.push(Event::SetLinearSrgb(linear_srgb));
        std::mem::replace(&mut self.s.borrow_mut().linear_srgb, linear_srgb)
    }
    fn technique(&self, effect: u32, technique: Technique) -> u32 {
        self.push(Event::Technique(effect, technique));
        TECH
    }
    fn param(&self, effect: u32, param: Param) -> u32 {
        assert_eq!(effect, EFFECT);
        self.push(Event::Param(effect, param));
        match param {
            Param::Image => IMAGE,
            Param::Multiplier => MULTIPLIER,
        }
    }
    fn set_float(&self, param: u32, value: f32) {
        self.push(Event::SetFloat(param, value));
    }
    fn technique_begin(&self, tech: u32) {
        assert!(!self.s.borrow().in_tech);
        self.s.borrow_mut().in_tech = true;
        self.push(Event::TechBegin(tech));
    }
    fn technique_begin_pass(&self, tech: u32, pass: usize) {
        assert!(self.s.borrow().in_tech && !self.s.borrow().in_pass);
        self.s.borrow_mut().in_pass = true;
        self.push(Event::PassBegin(tech, pass));
    }
    fn async_rotation(&self, (): ()) -> core::ffi::c_long {
        self.push(Event::Rotation);
        self.s.borrow().rotation
    }
    fn matrix_push(&self) {
        self.s.borrow_mut().matrix_depth += 1;
        self.push(Event::MatrixPush);
    }
    fn async_width(&self, (): ()) -> u32 {
        self.push(Event::Width);
        self.s.borrow().width
    }
    fn async_height(&self, (): ()) -> u32 {
        self.push(Event::Height);
        self.s.borrow().height
    }
    fn matrix_translate3f(&self, x: f32, y: f32, z: f32) {
        self.push(Event::Translate(x, y, z));
    }
    fn matrix_rotaa4f(&self, x: f32, y: f32, z: f32, angle: f32) {
        self.push(Event::Rotate(x, y, z, angle));
    }
    fn blend_state_push(&self) {
        self.s.borrow_mut().blend_depth += 1;
        self.push(Event::BlendPush);
    }
    fn blend_function(&self, src: i32, dest: i32) {
        assert!(self.s.borrow().blend_depth > 0, "blend set without a push");
        self.push(Event::BlendFunction(src, dest));
    }
    fn async_texrender(&self, (): ()) -> Option<u32> {
        self.push(Event::Texrender);
        self.s.borrow().texrender
    }
    fn texrender_texture(&self, texrender: u32) -> Option<u32> {
        self.push(Event::TexrenderTexture(texrender));
        self.s.borrow().texrender_texture
    }
    fn framebuffer_srgb_enabled(&self) -> bool {
        self.push(Event::FbSrgb);
        self.s.borrow().fb_srgb
    }
    fn enable_framebuffer_srgb(&self, enable: bool) {
        self.push(Event::EnableFbSrgb(enable));
        self.s.borrow_mut().fb_srgb = enable;
    }
    fn set_texture_srgb(&self, param: u32, tex: u32) {
        self.push(Event::SetTextureSrgb(param, tex));
    }
    fn set_texture(&self, param: u32, tex: u32) {
        self.push(Event::SetTexture(param, tex));
    }
    fn async_flip(&self, (): ()) -> bool {
        self.push(Event::Flip);
        self.s.borrow().flip
    }
    fn draw_sprite(&self, tex: u32, flip: u32, width: u32, height: u32) {
        self.push(Event::Draw(tex, flip, width, height));
    }
    fn blend_state_pop(&self) {
        let mut s = self.s.borrow_mut();
        assert!(s.blend_depth > 0, "blend pop without a push");
        s.blend_depth -= 1;
        drop(s);
        self.push(Event::BlendPop);
    }
    fn matrix_pop(&self) {
        let mut s = self.s.borrow_mut();
        assert!(s.matrix_depth > 0, "matrix pop without a push");
        s.matrix_depth -= 1;
        drop(s);
        self.push(Event::MatrixPop);
    }
    fn technique_end_pass(&self, tech: u32) {
        assert!(self.s.borrow().in_pass);
        self.s.borrow_mut().in_pass = false;
        self.push(Event::PassEnd(tech));
    }
    fn technique_end(&self, tech: u32) {
        assert!(self.s.borrow().in_tech && !self.s.borrow().in_pass);
        self.s.borrow_mut().in_tech = false;
        self.push(Event::TechEnd(tech));
    }
}

use Event::*;

const GATE: [Event; 3] = [FirstTexture, Active, Stale];

/// From the profiler's begin to the technique's lookup, for `technique`,
/// with `linear` as the flag set; `white` when the white level is read.
fn opening(technique: Technique, linear: bool, white: bool) -> Vec<Event> {
    let mut events = vec![
        Begin,
        SourceSpace,
        DefaultEffect,
        ColorSpace,
        LinearSrgb,
        LinearAlpha,
    ];
    if white {
        events.push(WhiteLevel);
    }
    events.extend([SetLinearSrgb(linear), Technique(EFFECT, technique)]);
    events
}

fn passes(multiplier: f32) -> [Event; 4] {
    [
        Param(EFFECT, Param::Multiplier),
        SetFloat(MULTIPLIER, multiplier),
        TechBegin(TECH),
        PassBegin(TECH, 0),
    ]
}

/// obs_source_draw_texture() of `tex` with `linear` linear sRGB, the
/// framebuffer flag `fb` before, `flip` as the sprite's flag.
fn drawn(tex: u32, linear: bool, fb: bool, flip: u32) -> Vec<Event> {
    vec![
        FirstTexture,
        Texrender,
        Param(EFFECT, Param::Image),
        LinearSrgb,
        FbSrgb,
        EnableFbSrgb(linear),
        if linear {
            SetTextureSrgb(IMAGE, tex)
        } else {
            SetTexture(IMAGE, tex)
        },
        Flip,
        Draw(tex, flip, 0, 0),
        EnableFbSrgb(fb),
    ]
}

/// The pass and technique ended, linear sRGB restored to `previous`, the
/// profiler ended.
fn closing(previous: bool) -> [Event; 4] {
    [
        PassEnd(TECH),
        TechEnd(TECH),
        SetLinearSrgb(previous),
        End(START_NS, TIMER),
    ]
}

fn seq(parts: &[&[Event]]) -> Vec<Event> {
    parts.iter().flat_map(|p| p.iter().copied()).collect()
}

// --- obs_source_render_async_video() ---------------------------------------

#[test]
fn render_draws_the_first_texture() {
    let m = Model::new();
    render_async_video(&m, ());
    assert_eq!(
        m.events(),
        seq(&[
            &GATE,
            &opening(Technique::Draw, false, false),
            &passes(1.0),
            &[Rotation],
            &drawn(TEX, false, false, 0),
            &closing(false),
        ])
    );
    m.balanced();
}

#[test]
fn render_without_a_texture_reads_only_the_texture() {
    let m = Model::new().with(|s| s.texture = None);
    render_async_video(&m, ());
    assert_eq!(m.events(), vec![FirstTexture]);
}

#[test]
fn render_inactive_stops_after_the_active_flag() {
    let m = Model::new().with(|s| s.active = false);
    render_async_video(&m, ());
    assert_eq!(m.events(), vec![FirstTexture, Active]);
}

#[test]
fn render_stale_stops_after_the_stale_flag() {
    let m = Model::new().with(|s| s.stale = true);
    render_async_video(&m, ());
    assert_eq!(m.events(), GATE.to_vec());
}

#[test]
fn render_flipped_draws_upside_down() {
    let m = Model::new().with(|s| s.flip = true);
    render_async_video(&m, ());
    let events = m.events();
    assert!(events.contains(&Draw(TEX, GS_FLIP_V, 0, 0)));
    assert_eq!(GS_FLIP_V, 2);
}

#[test]
fn render_with_linear_srgb_and_nonlinear_alpha_blends_one_invsrcalpha() {
    let m = Model::new().with(|s| s.linear_srgb = true);
    render_async_video(&m, ());
    assert_eq!(
        m.events(),
        seq(&[
            &GATE,
            &opening(Technique::DrawNonlinearAlpha, true, false),
            &passes(1.0),
            &[
                Rotation,
                BlendPush,
                BlendFunction(GS_BLEND_ONE, GS_BLEND_INVSRCALPHA)
            ],
            &drawn(TEX, true, false, 0),
            &[BlendPop],
            &closing(true),
        ])
    );
    assert_eq!((GS_BLEND_ONE, GS_BLEND_INVSRCALPHA), (1, 5));
    m.balanced();
}

#[test]
fn render_with_linear_alpha_keeps_the_blend() {
    let m = Model::new().with(|s| {
        s.linear_srgb = true;
        s.linear_alpha = true;
    });
    render_async_video(&m, ());
    assert_eq!(
        m.events(),
        seq(&[
            &GATE,
            &opening(Technique::Draw, true, false),
            &passes(1.0),
            &[Rotation],
            &drawn(TEX, true, false, 0),
            &closing(true),
        ])
    );
}

#[test]
fn render_into_scrgb_reads_the_white_level() {
    // An sRGB source into scRGB: linear sRGB (an SDR source into another
    // space), non-linear alpha, the multiplier white / 80.
    let m = Model::new().with(|s| s.current_space = GS_CS_709_SCRGB);
    render_async_video(&m, ());
    assert_eq!(
        m.events(),
        seq(&[
            &GATE,
            &opening(Technique::DrawNonlinearAlphaMultiply, true, true),
            &passes(300.0 / 80.0),
            &[
                Rotation,
                BlendPush,
                BlendFunction(GS_BLEND_ONE, GS_BLEND_INVSRCALPHA)
            ],
            &drawn(TEX, true, false, 0),
            &[BlendPop],
            &closing(false),
        ])
    );
}

#[test]
fn render_hdr_into_sdr_tonemaps_with_linear_srgb() {
    let m = Model::new().with(|s| s.source_space = GS_CS_709_EXTENDED);
    render_async_video(&m, ());
    assert_eq!(
        m.events(),
        seq(&[
            &GATE,
            &opening(Technique::DrawTonemap, true, false),
            &passes(1.0),
            &[Rotation],
            &drawn(TEX, true, false, 0),
            &closing(false),
        ])
    );
}

#[test]
fn render_restores_the_framebuffer_flag() {
    let m = Model::new().with(|s| s.fb_srgb = true);
    render_async_video(&m, ());
    assert!(
        m.events()
            .ends_with(&seq(&[&drawn(TEX, false, true, 0), &closing(false)]))
    );
    assert!(m.s.borrow().fb_srgb);
}

#[test]
fn render_rotated_pushes_turns_and_pops() {
    let m = Model::new().with(|s| s.rotation = 90);
    render_async_video(&m, ());
    assert_eq!(
        m.events(),
        seq(&[
            &GATE,
            &opening(Technique::Draw, false, false),
            &passes(1.0),
            &[
                Rotation,
                MatrixPush,
                Width,
                Height,
                Width,
                Height,
                Translate(0.0, 4.0, 0.0),
                Rotate(0.0, 0.0, -1.0, 90.0 * RAD_PER_DEGREE),
            ],
            &drawn(TEX, false, false, 0),
            &[MatrixPop],
            &closing(false),
        ])
    );
    m.balanced();
}

#[test]
fn render_rotated_with_nonlinear_alpha_pops_the_blend_first() {
    let m = Model::new().with(|s| {
        s.rotation = 180;
        s.linear_srgb = true;
    });
    render_async_video(&m, ());
    let events = m.events();
    let push = events.iter().position(|e| *e == MatrixPush).unwrap();
    let blend = events.iter().position(|e| *e == BlendPush).unwrap();
    let draw = events.iter().position(|e| matches!(e, Draw(..))).unwrap();
    let blend_pop = events.iter().position(|e| *e == BlendPop).unwrap();
    let pop = events.iter().position(|e| *e == MatrixPop).unwrap();
    assert!(push < blend && blend < draw && draw < blend_pop && blend_pop < pop);
    assert!(events.contains(&Translate(4.0, 3.0, 0.0)));
    m.balanced();
}

#[test]
fn render_through_the_texrender() {
    let m = Model::new().with(|s| s.texrender = Some(TR));
    render_async_video(&m, ());
    let events = m.events();
    assert!(events.ends_with(&seq(&[
        &[FirstTexture, Texrender, TexrenderTexture(TR)],
        &drawn(TR_TEX, false, false, 0)[2..],
        &closing(false)
    ])));
}

#[test]
fn render_with_an_empty_texrender_draws_nothing_but_closes() {
    let m = Model::new().with(|s| {
        s.texrender = Some(TR);
        s.texrender_texture = None;
    });
    render_async_video(&m, ());
    assert_eq!(
        m.events(),
        seq(&[
            &GATE,
            &opening(Technique::Draw, false, false),
            &passes(1.0),
            &[Rotation, FirstTexture, Texrender, TexrenderTexture(TR)],
            &closing(false),
        ])
    );
    m.balanced();
}

// --- rotate_async_video() ---------------------------------------------------

#[test]
fn rotate_moves_each_quarter_back_into_the_box() {
    for (rotation, x, y) in [
        (90, 0.0, 4.0),
        (180, 4.0, 3.0),
        (270, 3.0, 0.0),
        (45, 0.0, 0.0),
        (-90, 0.0, 0.0),
    ] {
        let m = Model::new().with(|s| s.rotation = rotation);
        rotate_async_video(&m, (), rotation);
        assert_eq!(
            m.events(),
            vec![
                Width,
                Height,
                Width,
                Height,
                Translate(x, y, 0.0),
                Rotate(0.0, 0.0, -1.0, radians(rotation)),
            ],
            "{rotation}"
        );
    }
}

#[test]
fn radians_is_one_f32_multiply() {
    // The f32 nearest pi / 180, as the C's literal rounds.
    assert_eq!(RAD_PER_DEGREE.to_bits(), 0x3C8E_FA35);
    for rotation in [0, 1, 90, 180, 270, 359, -1, 1 << 24, (1 << 24) + 1] {
        #[allow(clippy::as_conversions, clippy::cast_precision_loss)]
        let want = (rotation as f32) * f32::from_bits(0x3C8E_FA35);
        assert_eq!(radians(rotation).to_bits(), want.to_bits(), "{rotation}");
    }
}

// --- obs_source_draw_texture() ----------------------------------------------

#[test]
fn draw_texture_without_a_texture_does_nothing_more() {
    let m = Model::new().with(|s| s.texture = None);
    draw_texture(&m, (), EFFECT);
    assert_eq!(m.events(), vec![FirstTexture, Texrender]);
}

#[test]
fn draw_texture_prefers_the_texrender() {
    // The texrender's texture wins even when the first texture is NULL.
    let m = Model::new().with(|s| {
        s.texture = None;
        s.texrender = Some(TR);
    });
    draw_texture(&m, (), EFFECT);
    let mut want = drawn(TR_TEX, false, false, 0);
    want.insert(2, TexrenderTexture(TR));
    assert_eq!(m.events(), want);
}

#[test]
fn draw_texture_with_linear_srgb_sets_srgb_and_restores() {
    let m = Model::new().with(|s| {
        s.linear_srgb = true;
        s.flip = true;
    });
    draw_texture(&m, (), EFFECT);
    assert_eq!(m.events(), drawn(TEX, true, false, GS_FLIP_V));
    assert!(!m.s.borrow().fb_srgb);
}
