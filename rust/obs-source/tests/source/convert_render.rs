//! Tier 1: `obs_source::convert_render` over a recording model of a source
//! and the graphics state: the profiler bracket, `context.data`, the current
//! and the source's colour spaces, the format, the SDR white level,
//! `color_space_texrender` and its format, destroy, create, reset, begin,
//! end and texture, the base size, blending, the clear and the ortho, the
//! source's `video_render`, the default effect, the technique and params,
//! the framebuffer sRGB flag, the blend stack, the passes and the sprites,
//! one access at a time, mirroring the `test_source_convert_render` cases:
//! drawn straight, through a new, a kept and a remade texrender, a begin
//! that fails, and into and out of scRGB. The model fails a test on a pop
//! or end without its push or begin, and on a sprite outside a pass.
use obs_source::convert_render::{
    GS_BLEND_INVSRCALPHA, GS_BLEND_ONE, GS_CLEAR_COLOR, GS_ZS_NONE, Host, Param, size_f32,
    source_render,
};
use obs_source::draw_plan::{
    GS_CS_709_EXTENDED, GS_CS_709_SCRGB, GS_CS_SRGB, GS_CS_SRGB_16F, Technique,
};
use std::cell::RefCell;

/// The tokens: the source's data, the caller's effect, the default effect,
/// the technique, the params, the texrenders and their textures, the timer.
const DATA: u32 = 5;
const EFFECT: u32 = 10;
const DEFAULT_EFFECT: u32 = 11;
const TECH: u32 = 20;
const IMAGE: u32 = 30;
const MULTIPLIER: u32 = 31;
const TR: u32 = 50;
const NEW_TR: u32 = 51;
const OTHER_TR: u32 = 52;
const TIMER: u32 = 60;
const START_NS: u64 = 123_456;
/// The formats the model gives: `GS_RGBA` for SDR, `GS_RGBA16F` otherwise.
const GS_RGBA: i32 = 3;
const GS_RGBA16F: i32 = 10;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Event {
    Begin,
    End(u64, u32),
    Data,
    ColorSpace,
    SourceColorSpace(i32),
    Format(i32),
    WhiteLevel,
    Texrender,
    SetTexrender(Option<u32>),
    TexrenderFormat(Option<u32>),
    Destroy(Option<u32>),
    Create(i32, i32),
    Reset(Option<u32>),
    Width,
    Height,
    TexrenderBegin(Option<u32>, u32, u32, i32),
    Blending(bool),
    Clear(u32, [f32; 4], f32, u8),
    Ortho(f32, f32, f32, f32, f32, f32),
    VideoRender(u32, u32),
    TexrenderEnd(Option<u32>),
    DefaultEffect,
    Technique(u32, Technique),
    FbSrgb,
    EnableFbSrgb(bool),
    TexrenderTexture(Option<u32>),
    Param(u32, Param),
    SetTextureSrgb(u32, u32),
    SetFloat(u32, f32),
    BlendPush,
    BlendFunction(i32, i32),
    TechBegin(u32),
    PassBegin(u32, usize),
    Draw(u32, u32, u32, u32),
    PassEnd(u32),
    TechEnd(u32),
    BlendPop,
}

struct State {
    current_space: i32,
    source_space: i32,
    white: f32,
    texrender: Option<u32>,
    texrender_formats: Vec<(u32, i32)>,
    created: Option<u32>,
    width: u32,
    height: u32,
    begin_ok: bool,
    passes: usize,
    fb_srgb: bool,
    blending: bool,
    blend_depth: i32,
    in_texrender: bool,
    in_tech: bool,
    in_pass: bool,
    profiling: bool,
    /// What the source's `video_render` does to `color_space_texrender`.
    render_sets_texrender: Option<Option<u32>>,
    /// What `gs_texrender_get_format()` does to `color_space_texrender`.
    format_sets_texrender: Option<Option<u32>>,
    events: Vec<Event>,
}

struct Model {
    s: RefCell<State>,
}

impl Model {
    /// An sRGB source of 4 x 3 into an sRGB target, no texrender yet, a
    /// texrender begin that succeeds, a technique of one pass.
    fn new() -> Self {
        Model {
            s: RefCell::new(State {
                current_space: GS_CS_SRGB,
                source_space: GS_CS_SRGB,
                white: 300.0,
                texrender: None,
                texrender_formats: vec![(TR, GS_RGBA), (OTHER_TR, GS_RGBA16F)],
                created: Some(NEW_TR),
                width: 4,
                height: 3,
                begin_ok: true,
                passes: 1,
                fb_srgb: false,
                blending: true,
                blend_depth: 0,
                in_texrender: false,
                in_tech: false,
                in_pass: false,
                profiling: false,
                render_sets_texrender: None,
                format_sets_texrender: None,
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
    fn run(&self, effect: u32) -> Vec<Event> {
        source_render(self, 1, effect);
        let s = self.s.borrow();
        assert!(!s.profiling, "the profiler is left open");
        assert!(!s.in_texrender && !s.in_tech && !s.in_pass, "left begun");
        assert_eq!(s.blend_depth, 0, "the blend stack is unbalanced");
        assert!(s.blending, "blending is left off");
        drop(s);
        self.events()
    }
}

fn format_of(space: i32) -> i32 {
    if space == GS_CS_709_EXTENDED || space == GS_CS_709_SCRGB || space == GS_CS_SRGB_16F {
        GS_RGBA16F
    } else {
        GS_RGBA
    }
}

impl Host for Model {
    type Source = u32;
    type Data = u32;
    type Effect = u32;
    type Technique = u32;
    type Param = u32;
    type Texture = u32;
    type Texrender = u32;
    type Timer = u32;

    fn render_begin(&self) -> (u64, u32) {
        self.push(Event::Begin);
        let mut s = self.s.borrow_mut();
        assert!(!s.profiling);
        s.profiling = true;
        (START_NS, TIMER)
    }
    fn render_end(&self, source: u32, start: u64, timer: u32) {
        assert_eq!(source, 1);
        self.push(Event::End(start, timer));
        let mut s = self.s.borrow_mut();
        assert!(s.profiling, "end without begin");
        s.profiling = false;
    }
    fn data(&self, _: u32) -> u32 {
        self.push(Event::Data);
        DATA
    }
    fn color_space(&self) -> i32 {
        self.push(Event::ColorSpace);
        self.s.borrow().current_space
    }
    fn source_color_space(&self, _: u32, current: i32) -> i32 {
        self.push(Event::SourceColorSpace(current));
        self.s.borrow().source_space
    }
    fn format_from_space(&self, space: i32) -> i32 {
        self.push(Event::Format(space));
        format_of(space)
    }
    fn sdr_white_level(&self) -> f32 {
        self.push(Event::WhiteLevel);
        self.s.borrow().white
    }
    fn texrender(&self, _: u32) -> Option<u32> {
        self.push(Event::Texrender);
        self.s.borrow().texrender
    }
    fn set_texrender(&self, _: u32, texrender: Option<u32>) {
        self.push(Event::SetTexrender(texrender));
        self.s.borrow_mut().texrender = texrender;
    }
    fn texrender_format(&self, texrender: Option<u32>) -> i32 {
        self.push(Event::TexrenderFormat(texrender));
        let mut s = self.s.borrow_mut();
        if let Some(swapped) = s.format_sets_texrender {
            s.texrender = swapped;
        }
        s.texrender_formats
            .iter()
            .find(|(t, _)| Some(*t) == texrender)
            .map_or(0, |(_, f)| *f)
    }
    fn texrender_destroy(&self, texrender: Option<u32>) {
        self.push(Event::Destroy(texrender));
    }
    fn texrender_create(&self, format: i32, zsformat: i32) -> Option<u32> {
        self.push(Event::Create(format, zsformat));
        let mut s = self.s.borrow_mut();
        if let Some(t) = s.created {
            s.texrender_formats.push((t, format));
        }
        s.created
    }
    fn texrender_reset(&self, texrender: Option<u32>) {
        self.push(Event::Reset(texrender));
    }
    fn base_width(&self, _: u32) -> u32 {
        self.push(Event::Width);
        self.s.borrow().width
    }
    fn base_height(&self, _: u32) -> u32 {
        self.push(Event::Height);
        self.s.borrow().height
    }
    fn texrender_begin(&self, texrender: Option<u32>, cx: u32, cy: u32, space: i32) -> bool {
        self.push(Event::TexrenderBegin(texrender, cx, cy, space));
        let mut s = self.s.borrow_mut();
        let ok = texrender.is_some() && cx != 0 && cy != 0 && s.begin_ok;
        s.in_texrender = ok;
        ok
    }
    fn enable_blending(&self, enable: bool) {
        self.push(Event::Blending(enable));
        self.s.borrow_mut().blending = enable;
    }
    fn clear(&self, flags: u32, color: [f32; 4], depth: f32, stencil: u8) {
        self.push(Event::Clear(flags, color, depth, stencil));
    }
    fn ortho(&self, left: f32, right: f32, top: f32, bottom: f32, znear: f32, zfar: f32) {
        self.push(Event::Ortho(left, right, top, bottom, znear, zfar));
    }
    fn video_render(&self, _: u32, data: u32, effect: u32) {
        self.push(Event::VideoRender(data, effect));
        let mut s = self.s.borrow_mut();
        if let Some(texrender) = s.render_sets_texrender {
            s.texrender = texrender;
        }
    }
    fn texrender_end(&self, texrender: Option<u32>) {
        self.push(Event::TexrenderEnd(texrender));
        let mut s = self.s.borrow_mut();
        assert!(s.in_texrender, "texrender end without begin");
        s.in_texrender = false;
    }
    fn default_effect(&self) -> u32 {
        self.push(Event::DefaultEffect);
        DEFAULT_EFFECT
    }
    fn technique(&self, effect: u32, technique: Technique) -> u32 {
        self.push(Event::Technique(effect, technique));
        TECH
    }
    fn framebuffer_srgb_enabled(&self) -> bool {
        self.push(Event::FbSrgb);
        self.s.borrow().fb_srgb
    }
    fn enable_framebuffer_srgb(&self, enable: bool) {
        self.push(Event::EnableFbSrgb(enable));
        self.s.borrow_mut().fb_srgb = enable;
    }
    fn texrender_texture(&self, texrender: Option<u32>) -> u32 {
        self.push(Event::TexrenderTexture(texrender));
        texrender.map_or(0, |t| t + 100)
    }
    fn param(&self, effect: u32, param: Param) -> u32 {
        self.push(Event::Param(effect, param));
        match param {
            Param::Image => IMAGE,
            Param::Multiplier => MULTIPLIER,
        }
    }
    fn set_texture_srgb(&self, param: u32, tex: u32) {
        self.push(Event::SetTextureSrgb(param, tex));
    }
    fn set_float(&self, param: u32, value: f32) {
        self.push(Event::SetFloat(param, value));
    }
    fn blend_state_push(&self) {
        self.push(Event::BlendPush);
        self.s.borrow_mut().blend_depth += 1;
    }
    fn blend_function(&self, src: i32, dest: i32) {
        self.push(Event::BlendFunction(src, dest));
    }
    fn technique_begin(&self, tech: u32) -> usize {
        self.push(Event::TechBegin(tech));
        let mut s = self.s.borrow_mut();
        s.in_tech = true;
        s.passes
    }
    fn technique_begin_pass(&self, tech: u32, pass: usize) {
        self.push(Event::PassBegin(tech, pass));
        let mut s = self.s.borrow_mut();
        assert!(s.in_tech);
        s.in_pass = true;
    }
    fn draw_sprite(&self, tex: u32, flip: u32, width: u32, height: u32) {
        assert!(self.s.borrow().in_pass, "sprite outside a pass");
        self.push(Event::Draw(tex, flip, width, height));
    }
    fn technique_end_pass(&self, tech: u32) {
        self.push(Event::PassEnd(tech));
        let mut s = self.s.borrow_mut();
        assert!(s.in_pass, "pass end without begin");
        s.in_pass = false;
    }
    fn technique_end(&self, tech: u32) {
        self.push(Event::TechEnd(tech));
        let mut s = self.s.borrow_mut();
        assert!(s.in_tech, "technique end without begin");
        s.in_tech = false;
    }
    fn blend_state_pop(&self) {
        self.push(Event::BlendPop);
        let mut s = self.s.borrow_mut();
        assert!(s.blend_depth > 0, "blend pop without push");
        s.blend_depth -= 1;
    }
}

use Event as E;

/// The reads every render starts with, up to the format.
fn opening(current: i32, source: i32) -> Vec<Event> {
    vec![
        E::Begin,
        E::Data,
        E::ColorSpace,
        E::SourceColorSpace(current),
        E::Format(source),
    ]
}

/// The texrender drawn into the target with `technique`, `multiplier`,
/// `passes` sprites of the texture of `texrender`, the flag back to `fb`.
fn drawn(
    technique: Technique,
    multiplier: f32,
    texrender: u32,
    passes: usize,
    fb: bool,
) -> Vec<Event> {
    let tex = texrender + 100;
    let mut events = vec![
        E::DefaultEffect,
        E::Technique(DEFAULT_EFFECT, technique),
        E::FbSrgb,
        E::EnableFbSrgb(true),
        E::Texrender,
        E::TexrenderTexture(Some(texrender)),
        E::Param(DEFAULT_EFFECT, Param::Image),
        E::SetTextureSrgb(IMAGE, tex),
        E::Param(DEFAULT_EFFECT, Param::Multiplier),
        E::SetFloat(MULTIPLIER, multiplier),
        E::BlendPush,
        E::BlendFunction(GS_BLEND_ONE, GS_BLEND_INVSRCALPHA),
        E::TechBegin(TECH),
    ];
    for pass in 0..passes {
        events.extend([
            E::PassBegin(TECH, pass),
            E::Draw(tex, 0, 0, 0),
            E::PassEnd(TECH),
        ]);
    }
    events.extend([E::TechEnd(TECH), E::BlendPop, E::EnableFbSrgb(fb)]);
    events
}

/// The draw into the texrender of 4 x 3 in `space`, from its reset.
fn into_texrender(texrender: u32, space: i32) -> Vec<Event> {
    vec![
        E::Texrender,
        E::Reset(Some(texrender)),
        E::Width,
        E::Height,
        E::Texrender,
        E::TexrenderBegin(Some(texrender), 4, 3, space),
        E::Blending(false),
        E::Clear(GS_CLEAR_COLOR, [0.0; 4], 0.0, 0),
        E::Ortho(0.0, 4.0, 0.0, 3.0, -100.0, 100.0),
        E::VideoRender(DATA, EFFECT),
        E::Blending(true),
        E::Texrender,
        E::TexrenderEnd(Some(texrender)),
    ]
}

fn seq(parts: &[&[Event]]) -> Vec<Event> {
    parts.concat()
}

const END: Event = E::End(START_NS, TIMER);

#[test]
fn same_space_draws_straight() {
    let m = Model::new();
    assert_eq!(
        m.run(EFFECT),
        seq(&[
            &opening(GS_CS_SRGB, GS_CS_SRGB),
            &[E::VideoRender(DATA, EFFECT), END]
        ])
    );
}

#[test]
fn same_space_passes_a_null_effect_on() {
    let m = Model::new();
    assert_eq!(
        m.run(0),
        seq(&[
            &opening(GS_CS_SRGB, GS_CS_SRGB),
            &[E::VideoRender(DATA, 0), END]
        ])
    );
}

#[test]
fn sdr_classes_draw_straight_and_leave_the_texrender() {
    let m = Model::new().with(|s| {
        s.source_space = GS_CS_SRGB_16F;
        s.texrender = Some(TR);
    });
    assert_eq!(
        m.run(EFFECT),
        seq(&[
            &opening(GS_CS_SRGB, GS_CS_SRGB_16F),
            &[E::VideoRender(DATA, EFFECT), END]
        ])
    );
    assert_eq!(m.s.borrow().texrender, Some(TR));
}

#[test]
fn a_space_outside_the_enum_draws_straight() {
    let m = Model::new().with(|s| s.source_space = 99);
    assert_eq!(
        m.run(EFFECT),
        seq(&[
            &opening(GS_CS_SRGB, 99),
            &[E::VideoRender(DATA, EFFECT), END]
        ])
    );
}

#[test]
fn hdr_into_sdr_creates_the_texrender_and_tonemaps() {
    let m = Model::new().with(|s| s.source_space = GS_CS_709_EXTENDED);
    assert_eq!(
        m.run(EFFECT),
        seq(&[
            &opening(GS_CS_SRGB, GS_CS_709_EXTENDED),
            &[
                E::Texrender,
                E::Texrender,
                E::Create(GS_RGBA16F, GS_ZS_NONE),
                E::SetTexrender(Some(NEW_TR)),
            ],
            &into_texrender(NEW_TR, GS_CS_709_EXTENDED),
            &drawn(Technique::DrawTonemap, 1.0, NEW_TR, 1, false),
            &[END],
        ])
    );
    assert_eq!(m.s.borrow().texrender, Some(NEW_TR));
}

#[test]
fn a_texrender_of_the_same_format_is_kept() {
    let m = Model::new().with(|s| {
        s.source_space = GS_CS_SRGB;
        s.current_space = GS_CS_709_EXTENDED;
        s.texrender = Some(TR);
    });
    assert_eq!(
        m.run(EFFECT),
        seq(&[
            &opening(GS_CS_709_EXTENDED, GS_CS_SRGB),
            &[
                E::Texrender,
                E::Texrender,
                E::TexrenderFormat(Some(TR)),
                E::Texrender
            ],
            &into_texrender(TR, GS_CS_SRGB),
            &drawn(Technique::Draw, 1.0, TR, 1, false),
            &[END],
        ])
    );
}

#[test]
fn a_texrender_of_another_format_is_destroyed_and_made_again() {
    let m = Model::new().with(|s| {
        s.source_space = GS_CS_709_EXTENDED;
        s.texrender = Some(TR);
        s.fb_srgb = true;
    });
    assert_eq!(
        m.run(EFFECT),
        seq(&[
            &opening(GS_CS_SRGB, GS_CS_709_EXTENDED),
            &[
                E::Texrender,
                E::Texrender,
                E::TexrenderFormat(Some(TR)),
                E::Texrender,
                E::Destroy(Some(TR)),
                E::SetTexrender(None),
                E::Texrender,
                E::Create(GS_RGBA16F, GS_ZS_NONE),
                E::SetTexrender(Some(NEW_TR)),
            ],
            &into_texrender(NEW_TR, GS_CS_709_EXTENDED),
            &drawn(Technique::DrawTonemap, 1.0, NEW_TR, 1, true),
            &[END],
        ])
    );
    assert!(m.s.borrow().fb_srgb);
}

#[test]
fn sdr_into_scrgb_reads_the_white_level_and_multiplies() {
    let m = Model::new().with(|s| {
        s.current_space = GS_CS_709_SCRGB;
        s.texrender = Some(TR);
    });
    assert_eq!(
        m.run(EFFECT),
        seq(&[
            &opening(GS_CS_709_SCRGB, GS_CS_SRGB),
            &[E::WhiteLevel],
            &[
                E::Texrender,
                E::Texrender,
                E::TexrenderFormat(Some(TR)),
                E::Texrender
            ],
            &into_texrender(TR, GS_CS_SRGB),
            &drawn(Technique::DrawMultiply, 300.0 / 80.0, TR, 1, false),
            &[END],
        ])
    );
}

#[test]
fn scrgb_into_sdr_divides_by_the_white_level() {
    let m = Model::new().with(|s| {
        s.source_space = GS_CS_709_SCRGB;
        s.texrender = Some(OTHER_TR);
        s.white = 200.0;
    });
    assert_eq!(
        m.run(EFFECT),
        seq(&[
            &opening(GS_CS_SRGB, GS_CS_709_SCRGB),
            &[E::WhiteLevel],
            &[
                E::Texrender,
                E::Texrender,
                E::TexrenderFormat(Some(OTHER_TR)),
                E::Texrender
            ],
            &into_texrender(OTHER_TR, GS_CS_709_SCRGB),
            &drawn(
                Technique::DrawMultiplyTonemap,
                80.0 / 200.0,
                OTHER_TR,
                1,
                false
            ),
            &[END],
        ])
    );
}

#[test]
fn a_begin_that_fails_draws_nothing() {
    let m = Model::new().with(|s| {
        s.source_space = GS_CS_709_EXTENDED;
        s.texrender = Some(OTHER_TR);
        s.begin_ok = false;
    });
    assert_eq!(
        m.run(EFFECT),
        seq(&[
            &opening(GS_CS_SRGB, GS_CS_709_EXTENDED),
            &[
                E::Texrender,
                E::Texrender,
                E::TexrenderFormat(Some(OTHER_TR)),
                E::Texrender,
                E::Texrender,
                E::Reset(Some(OTHER_TR)),
                E::Width,
                E::Height,
                E::Texrender,
                E::TexrenderBegin(Some(OTHER_TR), 4, 3, GS_CS_709_EXTENDED),
                END,
            ],
        ])
    );
}

#[test]
fn a_zero_size_draws_nothing() {
    let m = Model::new().with(|s| {
        s.source_space = GS_CS_709_EXTENDED;
        s.width = 0;
    });
    let events = m.run(EFFECT);
    assert!(events.contains(&E::TexrenderBegin(Some(NEW_TR), 0, 3, GS_CS_709_EXTENDED)));
    assert!(!events.iter().any(|e| matches!(e, E::VideoRender(..))));
    assert_eq!(events.last(), Some(&END));
}

#[test]
fn a_create_that_fails_resets_and_begins_null() {
    let m = Model::new().with(|s| {
        s.source_space = GS_CS_709_EXTENDED;
        s.created = None;
    });
    assert_eq!(
        m.run(EFFECT),
        seq(&[
            &opening(GS_CS_SRGB, GS_CS_709_EXTENDED),
            &[
                E::Texrender,
                E::Texrender,
                E::Create(GS_RGBA16F, GS_ZS_NONE),
                E::SetTexrender(None),
                E::Texrender,
                E::Reset(None),
                E::Width,
                E::Height,
                E::Texrender,
                E::TexrenderBegin(None, 4, 3, GS_CS_709_EXTENDED),
                END,
            ],
        ])
    );
}

#[test]
fn every_pass_draws_one_sprite() {
    for passes in [0, 2, 3] {
        let m = Model::new().with(|s| {
            s.current_space = GS_CS_709_EXTENDED;
            s.texrender = Some(TR);
            s.passes = passes;
        });
        assert_eq!(
            m.run(EFFECT),
            seq(&[
                &opening(GS_CS_709_EXTENDED, GS_CS_SRGB),
                &[
                    E::Texrender,
                    E::Texrender,
                    E::TexrenderFormat(Some(TR)),
                    E::Texrender
                ],
                &into_texrender(TR, GS_CS_SRGB),
                &drawn(Technique::Draw, 1.0, TR, passes, false),
                &[END],
            ]),
            "{passes} passes"
        );
    }
}

/// The texrender is read again after the source's draw: one the source
/// swapped in is ended and drawn.
#[test]
fn the_texrender_is_read_again_after_the_draw() {
    let m = Model::new().with(|s| {
        s.current_space = GS_CS_709_EXTENDED;
        s.texrender = Some(TR);
        s.render_sets_texrender = Some(Some(OTHER_TR));
    });
    let events = m.run(EFFECT);
    let after = events
        .iter()
        .position(|e| matches!(e, E::VideoRender(..)))
        .unwrap();
    assert_eq!(
        events[after + 1..after + 4],
        [
            E::Blending(true),
            E::Texrender,
            E::TexrenderEnd(Some(OTHER_TR))
        ]
    );
    assert!(events.contains(&E::TexrenderTexture(Some(OTHER_TR))));
    assert!(events.contains(&E::SetTextureSrgb(IMAGE, OTHER_TR + 100)));
}

/// The texrender is read again for the destroy: one swapped in by the
/// format query is the one destroyed.
#[test]
fn the_texrender_is_read_again_for_the_destroy() {
    let m = Model::new().with(|s| {
        s.source_space = GS_CS_709_EXTENDED;
        s.texrender = Some(TR);
        s.format_sets_texrender = Some(Some(OTHER_TR));
    });
    let events = m.run(EFFECT);
    assert_eq!(
        events[5..11],
        [
            E::Texrender,
            E::Texrender,
            E::TexrenderFormat(Some(TR)),
            E::Texrender,
            E::Destroy(Some(OTHER_TR)),
            E::SetTexrender(None),
        ]
    );
}

#[test]
fn the_white_level_is_not_read_without_scrgb() {
    for (source, current) in [
        (GS_CS_SRGB, GS_CS_SRGB),
        (GS_CS_709_EXTENDED, GS_CS_SRGB),
        (GS_CS_SRGB, GS_CS_709_EXTENDED),
    ] {
        let m = Model::new().with(|s| {
            s.source_space = source;
            s.current_space = current;
        });
        assert!(!m.run(EFFECT).contains(&E::WhiteLevel));
    }
}

#[test]
fn size_f32_rounds_like_the_c_conversion() {
    assert_eq!(size_f32(0), 0.0);
    assert_eq!(size_f32(1920), 1920.0);
    assert_eq!(size_f32(16_777_217), 16_777_216.0);
    assert_eq!(size_f32(u32::MAX), 4_294_967_296.0);
}

#[test]
fn the_param_names_are_the_default_effects() {
    assert_eq!(Param::Image.name(), c"image");
    assert_eq!(Param::Multiplier.name(), c"multiplier");
}
