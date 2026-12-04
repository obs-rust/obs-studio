//! Tier 1 for `render_filter_bypass()` and `render_filter_tex()`: the draws
//! test_source_process_filter_end.c pins (the bypass and texture draws, an
//! unknown technique, linear sRGB restored) on a model that records every
//! graphics call in order, plus every pass count up to a few and proptests.
use obs_source::filter_draw::{FilterDraw, render_bypass, render_tex};
use proptest::prelude::*;

const TARGET: u8 = 7;
const EFFECT: u8 = 3;
const NAME: u8 = 9;
const TECH: u8 = 5;
const IMAGE: u8 = 11;
const TEX: u8 = 13;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Technique(Option<u8>, u8),
    ImageParam(Option<u8>),
    LinearSrgb,
    FramebufferSrgb,
    EnableFramebufferSrgb(bool),
    SetTextureSrgb(Option<u8>, u8),
    SetTexture(Option<u8>, u8),
    Begin(Option<u8>),
    BeginPass(Option<u8>, usize),
    Render(u8),
    Sprite(u8, u32, u32, u32),
    EndPass(Option<u8>),
    End(Option<u8>),
}

struct Model {
    effect: Option<u8>,
    tech: bool,
    image: bool,
    linear: bool,
    framebuffer_srgb: bool,
    passes: usize,
    steps: Vec<Step>,
}

impl Model {
    /// A one-pass technique of an effect with an `"image"`, linear sRGB
    /// off, framebuffer sRGB off.
    fn new() -> Self {
        Self {
            effect: Some(EFFECT),
            tech: true,
            image: true,
            linear: false,
            framebuffer_srgb: false,
            passes: 1,
            steps: Vec::new(),
        }
    }

    fn bypass(mut self) -> Vec<Step> {
        let effect = self.effect;
        render_bypass(&mut self, TARGET, effect, NAME);
        self.steps
    }

    fn tex(mut self, width: u32, height: u32) -> (Vec<Step>, bool) {
        let effect = self.effect;
        render_tex(&mut self, TEX, effect, width, height, NAME);
        (self.steps, self.framebuffer_srgb)
    }
}

impl FilterDraw for Model {
    type Source = u8;
    type Effect = Option<u8>;
    type Name = u8;
    type Technique = Option<u8>;
    type Param = Option<u8>;
    type Texture = u8;

    fn technique(&mut self, effect: Option<u8>, name: u8) -> Option<u8> {
        self.steps.push(Step::Technique(effect, name));
        effect.and(self.tech.then_some(TECH))
    }
    fn image_param(&mut self, effect: Option<u8>) -> Option<u8> {
        self.steps.push(Step::ImageParam(effect));
        effect.and(self.image.then_some(IMAGE))
    }
    fn linear_srgb(&mut self) -> bool {
        self.steps.push(Step::LinearSrgb);
        self.linear
    }
    fn framebuffer_srgb_enabled(&mut self) -> bool {
        self.steps.push(Step::FramebufferSrgb);
        self.framebuffer_srgb
    }
    fn enable_framebuffer_srgb(&mut self, enable: bool) {
        self.steps.push(Step::EnableFramebufferSrgb(enable));
        self.framebuffer_srgb = enable;
    }
    fn set_texture_srgb(&mut self, param: Option<u8>, tex: u8) {
        self.steps.push(Step::SetTextureSrgb(param, tex));
    }
    fn set_texture(&mut self, param: Option<u8>, tex: u8) {
        self.steps.push(Step::SetTexture(param, tex));
    }
    fn technique_begin(&mut self, tech: Option<u8>) -> usize {
        self.steps.push(Step::Begin(tech));
        if tech.is_some() { self.passes } else { 0 }
    }
    fn begin_pass(&mut self, tech: Option<u8>, pass: usize) {
        self.steps.push(Step::BeginPass(tech, pass));
    }
    fn video_render(&mut self, target: u8) {
        self.steps.push(Step::Render(target));
    }
    fn draw_sprite(&mut self, tex: u8, flip: u32, width: u32, height: u32) {
        self.steps.push(Step::Sprite(tex, flip, width, height));
    }
    fn end_pass(&mut self, tech: Option<u8>) {
        self.steps.push(Step::EndPass(tech));
    }
    fn technique_end(&mut self, tech: Option<u8>) {
        self.steps.push(Step::End(tech));
    }
}

/// The bypass steps for `passes` passes of `tech` on `effect`.
fn bypass_steps(effect: Option<u8>, tech: Option<u8>, passes: usize) -> Vec<Step> {
    let mut steps = vec![Step::Technique(effect, NAME), Step::Begin(tech)];
    for pass in 0..passes {
        steps.push(Step::BeginPass(tech, pass));
        steps.push(Step::Render(TARGET));
        steps.push(Step::EndPass(tech));
    }
    steps.push(Step::End(tech));
    steps
}

/// The texture draw's steps.
#[expect(clippy::too_many_arguments, reason = "one per input of the C")]
fn tex_steps(
    effect: Option<u8>,
    tech: Option<u8>,
    image: Option<u8>,
    linear: bool,
    previous: bool,
    passes: usize,
    width: u32,
    height: u32,
) -> Vec<Step> {
    let mut steps = vec![
        Step::Technique(effect, NAME),
        Step::ImageParam(effect),
        Step::LinearSrgb,
        Step::FramebufferSrgb,
        Step::EnableFramebufferSrgb(linear),
        if linear {
            Step::SetTextureSrgb(image, TEX)
        } else {
            Step::SetTexture(image, TEX)
        },
        Step::Begin(tech),
    ];
    for pass in 0..passes {
        steps.push(Step::BeginPass(tech, pass));
        steps.push(Step::Sprite(TEX, 0, width, height));
        steps.push(Step::EndPass(tech));
    }
    steps.push(Step::End(tech));
    steps.push(Step::EnableFramebufferSrgb(previous));
    steps
}

// test_source_process_filter_end.c, the bypass draw: the target rendered
// once through the technique's one pass.
#[test]
fn bypass_renders_the_target_in_each_pass() {
    assert_eq!(
        Model::new().bypass(),
        bypass_steps(Some(EFFECT), Some(TECH), 1)
    );
    for passes in 0..=4 {
        let mut m = Model::new();
        m.passes = passes;
        assert_eq!(
            m.bypass(),
            bypass_steps(Some(EFFECT), Some(TECH), passes),
            "{passes} passes"
        );
    }
}

// test_source_process_filter_end.c, an unknown technique: the NULL
// technique is still begun and ended, nothing is drawn.
#[test]
fn bypass_hands_an_unknown_technique_on() {
    let mut m = Model::new();
    m.tech = false;
    assert_eq!(m.bypass(), bypass_steps(Some(EFFECT), None, 0));
    let mut m = Model::new();
    m.effect = None;
    assert_eq!(m.bypass(), bypass_steps(None, None, 0));
}

// test_source_process_filter_end.c, the texture draw: the texture set as
// the image, drawn as a sprite of the given size in the pass.
#[test]
fn tex_draws_the_texture_as_a_sprite() {
    let (steps, after) = Model::new().tex(64, 32);
    assert_eq!(
        steps,
        tex_steps(
            Some(EFFECT),
            Some(TECH),
            Some(IMAGE),
            false,
            false,
            1,
            64,
            32
        )
    );
    assert!(!after);
    for passes in 0..=4 {
        let mut m = Model::new();
        m.passes = passes;
        assert_eq!(
            m.tex(3, 5).0,
            tex_steps(
                Some(EFFECT),
                Some(TECH),
                Some(IMAGE),
                false,
                false,
                passes,
                3,
                5
            ),
            "{passes} passes"
        );
    }
}

// test_source_process_filter_end.c, linear sRGB: the sRGB setter, the
// framebuffer's sRGB on for the draw and the previous state put back.
#[test]
fn tex_follows_linear_srgb_and_restores_the_framebuffer() {
    for previous in [false, true] {
        let mut m = Model::new();
        m.linear = true;
        m.framebuffer_srgb = previous;
        let (steps, after) = m.tex(8, 8);
        assert_eq!(
            steps,
            tex_steps(
                Some(EFFECT),
                Some(TECH),
                Some(IMAGE),
                true,
                previous,
                1,
                8,
                8
            )
        );
        assert_eq!(after, previous);

        let mut m = Model::new();
        m.framebuffer_srgb = previous;
        let (steps, after) = m.tex(8, 8);
        assert_eq!(
            steps,
            tex_steps(
                Some(EFFECT),
                Some(TECH),
                Some(IMAGE),
                false,
                previous,
                1,
                8,
                8
            )
        );
        assert_eq!(after, previous);
    }
}

// An unknown technique and no image parameter: both NULLs handed on, the
// framebuffer still restored.
#[test]
fn tex_hands_missing_lookups_on() {
    let mut m = Model::new();
    m.tech = false;
    m.image = false;
    m.framebuffer_srgb = true;
    let (steps, after) = m.tex(1, 1);
    assert_eq!(
        steps,
        tex_steps(Some(EFFECT), None, None, false, true, 0, 1, 1)
    );
    assert!(after);
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn bypass_steps_follow_the_c(effect: bool, tech: bool, passes in 0usize..16) {
        let mut m = Model::new();
        m.effect = effect.then_some(EFFECT);
        m.tech = tech;
        m.passes = passes;
        let found = (effect && tech).then_some(TECH);
        let drawn = if found.is_some() { passes } else { 0 };
        prop_assert_eq!(m.bypass(), bypass_steps(effect.then_some(EFFECT), found, drawn));
    }

    #[test]
    fn tex_steps_follow_the_c(
        effect: bool,
        tech: bool,
        image: bool,
        linear: bool,
        previous: bool,
        passes in 0usize..16,
        width: u32,
        height: u32,
    ) {
        let mut m = Model::new();
        m.effect = effect.then_some(EFFECT);
        m.tech = tech;
        m.image = image;
        m.linear = linear;
        m.framebuffer_srgb = previous;
        m.passes = passes;
        let found = (effect && tech).then_some(TECH);
        let param = (effect && image).then_some(IMAGE);
        let drawn = if found.is_some() { passes } else { 0 };
        let (steps, after) = m.tex(width, height);
        prop_assert_eq!(
            steps,
            tex_steps(effect.then_some(EFFECT), found, param, linear, previous, drawn, width, height)
        );
        prop_assert_eq!(after, previous);
    }
}
