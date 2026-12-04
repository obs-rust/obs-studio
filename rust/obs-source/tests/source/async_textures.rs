//! Tier 1: `obs_source::async_textures` over a recording model of an async
//! source, its frame, the caller's texture array and the graphics state:
//! the frame's flip, flags, format, range, transfer, `max_luminance` and
//! colour matrix, `async_flip`, `async_linear_alpha`,
//! `async_gpu_conversion`, `async_width` and `async_height`, the textures,
//! the debug marker, the texrender, the conversion effect and its technique
//! and params, the framebuffer sRGB flag, blending, the passes, the HDR
//! levels, the HLG exponent, the sets and the draw, one access at a time,
//! mirroring the `test_source_async_textures` cases: a plain frame (with and
//! without a first texture), its flip and linear alpha, a frame that is
//! neither plain nor drawn, the texrender with one to eight planes, a
//! limited range frame, linear output, the HDR levels, a texrender that
//! does not begin, and the single-texture wrapper. The model fails a test
//! on an end without its begin, a set or draw outside the pass, and a
//! bracket left open.
use obs_source::async_textures::{
    GS_TRIS, Host, MAX_AV_PLANES, Param, update_async_texrender, update_async_texture,
    update_async_textures, upload_raw_frame,
};
use obs_source::async_upload::{video_format, video_trc};
use std::cell::RefCell;
use std::ffi::CStr;

/// The effect, technique and texrender tokens; textures are 100 + plane.
const EFFECT: u32 = 10;
const TECH: u32 = 20;
const TR: u32 = 50;

fn tex(plane: usize) -> u32 {
    100 + u32::try_from(plane).unwrap()
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Event {
    FrameFlip,
    FrameFlags,
    FrameFormat,
    FrameFullRange,
    FrameTrc,
    FrameMaxLuminance,
    FrameColorRow(usize),
    SetFlip(bool),
    SetLinearAlpha(bool),
    GpuConversion,
    Width,
    Height,
    Texture(usize),
    SetImage(Option<u32>, usize),
    MarkerBegin,
    MarkerEnd,
    Reset(u32),
    Effect,
    Technique(u32, Option<&'static CStr>),
    Begin(u32, u32, u32),
    FbSrgb,
    EnableFbSrgb(bool),
    Blending(bool),
    TechBegin(u32),
    PassBegin(u32, usize),
    Param(u32, Param),
    SetTexture(Param, u32),
    SetFloat(Param, u32),
    PeakField,
    White,
    HlgExponent(u32),
    PeakLevel,
    SetVec4(Param, [u32; 4]),
    RangeMin(Param),
    RangeMax(Param),
    Draw(i32, u32, u32),
    PassEnd(u32),
    TechEnd(u32),
    End(u32),
}

struct State {
    flip: bool,
    flags: u8,
    format: i32,
    full_range: bool,
    trc: u8,
    max_luminance: u16,
    matrix: [f32; 16],
    gpu_conversion: bool,
    width: u32,
    height: u32,
    textures: [Option<u32>; MAX_AV_PLANES],
    begins: bool,
    fb_srgb: bool,
    blending: bool,
    peak_field: f32,
    white: f32,
    peak_level: f32,
    async_flip: Option<bool>,
    async_linear_alpha: Option<bool>,
    marker: i32,
    in_texrender: bool,
    in_tech: bool,
    in_pass: bool,
    events: Vec<Event>,
}

struct Model {
    s: RefCell<State>,
}

/// The colour matrix rows of the model's frame: 0.25 apart from 1.
fn matrix() -> [f32; 16] {
    core::array::from_fn(|i| 1.0 + 0.25 * f32::from(u8::try_from(i).unwrap()))
}

impl Model {
    /// A full-range BGRA frame of 4 x 3 for a source without a GPU
    /// conversion, one texture, not flipped, no flags.
    fn new() -> Self {
        let mut textures = [None; MAX_AV_PLANES];
        textures[0] = Some(tex(0));
        Model {
            s: RefCell::new(State {
                flip: false,
                flags: 0,
                format: video_format::BGRA,
                full_range: true,
                trc: video_trc::SRGB,
                max_luminance: 0,
                matrix: matrix(),
                gpu_conversion: false,
                width: 4,
                height: 3,
                textures,
                begins: true,
                fb_srgb: false,
                blending: true,
                peak_field: 1000.0,
                white: 300.0,
                peak_level: 1000.0,
                async_flip: None,
                async_linear_alpha: None,
                marker: 0,
                in_texrender: false,
                in_tech: false,
                in_pass: false,
                events: Vec::new(),
            }),
        }
    }
    /// An NV12 frame for a source converting on the GPU into a texrender:
    /// the luma and chroma textures.
    fn nv12() -> Self {
        Self::new().with(|s| {
            s.format = video_format::NV12;
            s.gpu_conversion = true;
            s.textures[1] = Some(tex(1));
        })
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
    /// Every bracket closed, blending back on.
    #[track_caller]
    fn balanced(&self) {
        let s = self.s.borrow();
        assert_eq!(s.marker, 0, "debug marker");
        assert!(!s.in_texrender && !s.in_tech && !s.in_pass);
        assert!(s.blending, "blending left off");
    }
    #[track_caller]
    fn in_pass(&self) {
        let s = self.s.borrow();
        assert!(s.in_texrender && s.in_tech && s.in_pass, "outside the pass");
    }
}

impl Host for Model {
    type Source = ();
    type Frame = ();
    type Textures = ();
    type Texture = u32;
    type Texrender = u32;
    type Effect = u32;
    type Technique = u32;
    type Param = Param;
    fn frame_flip(&self, (): ()) -> bool {
        self.push(Event::FrameFlip);
        self.s.borrow().flip
    }
    fn frame_flags(&self, (): ()) -> u8 {
        self.push(Event::FrameFlags);
        self.s.borrow().flags
    }
    fn frame_format(&self, (): ()) -> i32 {
        self.push(Event::FrameFormat);
        self.s.borrow().format
    }
    fn frame_full_range(&self, (): ()) -> bool {
        self.push(Event::FrameFullRange);
        self.s.borrow().full_range
    }
    fn frame_trc(&self, (): ()) -> u8 {
        self.push(Event::FrameTrc);
        self.s.borrow().trc
    }
    fn frame_max_luminance(&self, (): ()) -> u16 {
        self.push(Event::FrameMaxLuminance);
        self.s.borrow().max_luminance
    }
    fn frame_color_row(&self, (): (), row: usize) -> [f32; 4] {
        self.push(Event::FrameColorRow(row));
        let m = self.s.borrow().matrix;
        [m[4 * row], m[4 * row + 1], m[4 * row + 2], m[4 * row + 3]]
    }
    fn set_async_flip(&self, (): (), flip: bool) {
        self.push(Event::SetFlip(flip));
        self.s.borrow_mut().async_flip = Some(flip);
    }
    fn set_async_linear_alpha(&self, (): (), linear_alpha: bool) {
        self.push(Event::SetLinearAlpha(linear_alpha));
        self.s.borrow_mut().async_linear_alpha = Some(linear_alpha);
    }
    fn async_gpu_conversion(&self, (): ()) -> bool {
        self.push(Event::GpuConversion);
        self.s.borrow().gpu_conversion
    }
    fn async_width(&self, (): ()) -> u32 {
        self.push(Event::Width);
        self.s.borrow().width
    }
    fn async_height(&self, (): ()) -> u32 {
        self.push(Event::Height);
        self.s.borrow().height
    }
    fn texture(&self, (): (), plane: usize) -> Option<u32> {
        self.push(Event::Texture(plane));
        self.s.borrow().textures[plane]
    }
    fn set_image(&self, tex: Option<u32>, (): (), plane: usize) {
        assert!(!self.s.borrow().in_pass, "upload inside the pass");
        self.push(Event::SetImage(tex, plane));
    }
    fn marker_begin(&self) {
        self.s.borrow_mut().marker += 1;
        self.push(Event::MarkerBegin);
    }
    fn marker_end(&self) {
        assert!(self.s.borrow().marker > 0, "marker ended without a begin");
        self.s.borrow_mut().marker -= 1;
        self.push(Event::MarkerEnd);
    }
    fn texrender_reset(&self, texrender: u32) {
        self.push(Event::Reset(texrender));
    }
    fn conversion_effect(&self) -> u32 {
        self.push(Event::Effect);
        EFFECT
    }
    fn technique(&self, effect: u32, name: Option<&'static CStr>) -> u32 {
        self.push(Event::Technique(effect, name));
        TECH
    }
    fn texrender_begin(&self, texrender: u32, cx: u32, cy: u32) -> bool {
        self.push(Event::Begin(texrender, cx, cy));
        let begins = self.s.borrow().begins;
        self.s.borrow_mut().in_texrender = begins;
        begins
    }
    fn framebuffer_srgb_enabled(&self) -> bool {
        self.push(Event::FbSrgb);
        self.s.borrow().fb_srgb
    }
    fn enable_framebuffer_srgb(&self, enable: bool) {
        self.push(Event::EnableFbSrgb(enable));
        self.s.borrow_mut().fb_srgb = enable;
    }
    fn enable_blending(&self, enable: bool) {
        self.push(Event::Blending(enable));
        self.s.borrow_mut().blending = enable;
    }
    fn technique_begin(&self, tech: u32) {
        assert!(
            self.s.borrow().in_texrender,
            "technique outside the texrender"
        );
        self.s.borrow_mut().in_tech = true;
        self.push(Event::TechBegin(tech));
    }
    fn technique_begin_pass(&self, tech: u32, pass: usize) {
        assert!(self.s.borrow().in_tech, "pass outside the technique");
        self.s.borrow_mut().in_pass = true;
        self.push(Event::PassBegin(tech, pass));
    }
    fn param(&self, effect: u32, param: Param) -> Param {
        self.push(Event::Param(effect, param));
        param
    }
    fn set_texture(&self, param: Param, tex: u32) {
        self.in_pass();
        self.push(Event::SetTexture(param, tex));
    }
    fn set_float(&self, param: Param, value: f32) {
        self.in_pass();
        self.push(Event::SetFloat(param, value.to_bits()));
    }
    fn hdr_nominal_peak_level_field(&self) -> f32 {
        self.push(Event::PeakField);
        self.s.borrow().peak_field
    }
    fn sdr_white_level(&self) -> f32 {
        self.push(Event::White);
        self.s.borrow().white
    }
    fn hlg_exponent(&self, hlg_peak_level: f32) -> f32 {
        self.push(Event::HlgExponent(hlg_peak_level.to_bits()));
        0.2 + 0.42 * (hlg_peak_level / 1000.0).log10()
    }
    fn hdr_nominal_peak_level(&self) -> f32 {
        self.push(Event::PeakLevel);
        self.s.borrow().peak_level
    }
    fn set_vec4(&self, param: Param, value: [f32; 4]) {
        self.in_pass();
        self.push(Event::SetVec4(param, value.map(f32::to_bits)));
    }
    fn set_range_min(&self, param: Param, (): ()) {
        self.in_pass();
        self.push(Event::RangeMin(param));
    }
    fn set_range_max(&self, param: Param, (): ()) {
        self.in_pass();
        self.push(Event::RangeMax(param));
    }
    fn draw(&self, mode: i32, start: u32, count: u32) {
        self.in_pass();
        self.push(Event::Draw(mode, start, count));
    }
    fn technique_end_pass(&self, tech: u32) {
        assert!(self.s.borrow().in_pass, "pass ended without a begin");
        self.s.borrow_mut().in_pass = false;
        self.push(Event::PassEnd(tech));
    }
    fn technique_end(&self, tech: u32) {
        let s = self.s.borrow();
        assert!(s.in_tech && !s.in_pass, "technique ended out of order");
        drop(s);
        self.s.borrow_mut().in_tech = false;
        self.push(Event::TechEnd(tech));
    }
    fn texrender_end(&self, texrender: u32) {
        let s = self.s.borrow();
        assert!(s.in_texrender && !s.in_tech, "texrender ended out of order");
        drop(s);
        self.s.borrow_mut().in_texrender = false;
        self.push(Event::End(texrender));
    }
}

use Event as E;

/// The flip and flags reads and stores every call starts with.
fn stores(flip: bool, linear_alpha: bool) -> [Event; 5] {
    [
        E::FrameFlip,
        E::SetFlip(flip),
        E::FrameFlags,
        E::SetLinearAlpha(linear_alpha),
        E::GpuConversion,
    ]
}

/// `get_convert_type()`'s three reads.
const CONVERT_TYPE: [Event; 3] = [E::FrameFormat, E::FrameFullRange, E::FrameTrc];

/// The upload of every plane in `planes` (each texture read, then set).
fn uploads(planes: &[usize]) -> Vec<Event> {
    let mut v = CONVERT_TYPE.to_vec();
    for plane in 0..MAX_AV_PLANES {
        v.push(E::Texture(plane));
        if planes.contains(&plane) {
            v.push(E::SetImage(Some(tex(plane)), plane));
        }
    }
    v
}

/// The opening of the texrender draw up to its begin at `cx` x `cy`.
fn opening(planes: &[usize], name: &'static CStr, cx: u32, cy: u32) -> Vec<Event> {
    seq(&[
        &[E::MarkerBegin, E::Reset(TR)],
        &uploads(planes),
        &[E::Width, E::Height],
        &CONVERT_TYPE,
        &[
            E::Effect,
            E::Technique(EFFECT, Some(name)),
            E::FrameFormat,
            E::Begin(TR, cx, cy),
        ],
    ])
}

fn bits(value: f32) -> u32 {
    value.to_bits()
}

fn float(param: Param, value: f32) -> [Event; 2] {
    [E::Param(EFFECT, param), E::SetFloat(param, bits(value))]
}

/// The size uniforms of `cx` x `cy`.
fn sizes(cx: u32, cy: u32) -> Vec<Event> {
    let (w, h) = (
        f32::from(u16::try_from(cx).unwrap()),
        f32::from(u16::try_from(cy).unwrap()),
    );
    seq(&[
        &float(Param::Width, w),
        &float(Param::Height, h),
        &float(Param::WidthD2, w * 0.5),
        &float(Param::HeightD2, h * 0.5),
        &float(Param::WidthX2I, 0.5 / w),
        &float(Param::HeightX2I, 0.5 / h),
    ])
}

/// The HDR parameters of an SDR frame at the model's levels.
fn hdr(white: f32, max_luminance: u16) -> Vec<Event> {
    // log10(1000 / 1000) is 0
    let exponent = 0.2_f32;
    seq(&[
        &[E::PeakField, E::FrameTrc, E::White],
        &float(Param::MaximumOverSdrWhiteNits, 10000.0 / white),
        &[E::HlgExponent(bits(1000.0))],
        &float(Param::HlgExponent, exponent),
        &[E::FrameMaxLuminance],
        &float(Param::HdrLw, f32::from(max_luminance)),
        &[E::PeakLevel],
        &float(Param::HdrLmax, 1000.0),
    ])
}

/// The colour vectors of the model's matrix.
fn vecs() -> Vec<Event> {
    let m = matrix();
    let row = |r: usize| [m[4 * r], m[4 * r + 1], m[4 * r + 2], m[4 * r + 3]].map(bits);
    vec![
        E::FrameColorRow(0),
        E::FrameColorRow(1),
        E::FrameColorRow(2),
        E::Param(EFFECT, Param::ColorVec0),
        E::SetVec4(Param::ColorVec0, row(0)),
        E::Param(EFFECT, Param::ColorVec1),
        E::SetVec4(Param::ColorVec1, row(1)),
        E::Param(EFFECT, Param::ColorVec2),
        E::SetVec4(Param::ColorVec2, row(2)),
    ]
}

/// From the range check to the marker's end.
fn closing(limited: bool, previous: bool) -> Vec<Event> {
    let mut v = vec![E::FrameFullRange];
    if limited {
        v.extend([
            E::Param(EFFECT, Param::ColorRangeMin),
            E::RangeMin(Param::ColorRangeMin),
            E::Param(EFFECT, Param::ColorRangeMax),
            E::RangeMax(Param::ColorRangeMax),
        ]);
    }
    v.extend([
        E::Draw(GS_TRIS, 0, 3),
        E::PassEnd(TECH),
        E::TechEnd(TECH),
        E::Blending(true),
        E::EnableFbSrgb(previous),
        E::End(TR),
        E::MarkerEnd,
    ]);
    v
}

/// The draw inside the begun texrender, the images of `images` set.
fn inside(images: &[(usize, Param)], linear: bool) -> Vec<Event> {
    let mut v = vec![
        E::FbSrgb,
        E::EnableFbSrgb(linear),
        E::Blending(false),
        E::TechBegin(TECH),
        E::PassBegin(TECH, 0),
    ];
    for plane in 0..4 {
        v.push(E::Texture(plane));
        if let Some(&(_, param)) = images.iter().find(|(p, _)| *p == plane) {
            v.push(E::Param(EFFECT, param));
            v.push(E::SetTexture(param, tex(plane)));
        }
    }
    v
}

fn seq(parts: &[&[Event]]) -> Vec<Event> {
    parts.iter().flat_map(|p| p.iter().copied()).collect()
}

// ------------------------------------------------------------ the route

#[test]
fn plain_frame_sets_the_first_texture_from_plane_0() {
    let m = Model::new();
    assert!(update_async_textures(&m, (), (), (), None));
    assert_eq!(
        m.events(),
        seq(&[
            &stores(false, false),
            &CONVERT_TYPE,
            &[E::Texture(0), E::SetImage(Some(tex(0)), 0)],
        ])
    );
    m.balanced();
}

#[test]
fn plain_frame_without_a_first_texture_still_sets_null() {
    let m = Model::new().with(|s| s.textures[0] = None);
    assert!(update_async_textures(&m, (), (), (), None));
    assert_eq!(
        m.events(),
        seq(&[
            &stores(false, false),
            &CONVERT_TYPE,
            &[E::Texture(0), E::SetImage(None, 0)],
        ])
    );
}

#[test]
fn flip_and_linear_alpha_are_stored_first() {
    let m = Model::new().with(|s| {
        s.flip = true;
        s.flags = 1;
    });
    assert!(update_async_textures(&m, (), (), (), None));
    assert_eq!(m.events()[..5], stores(true, true));
    assert_eq!(m.s.borrow().async_flip, Some(true));
    assert_eq!(m.s.borrow().async_linear_alpha, Some(true));

    // Only OBS_SOURCE_FRAME_LINEAR_ALPHA counts.
    let m = Model::new().with(|s| s.flags = 0xfe);
    update_async_textures(&m, (), (), (), None);
    assert_eq!(m.s.borrow().async_linear_alpha, Some(false));
}

#[test]
fn converted_frame_without_a_gpu_conversion_uploads_nothing() {
    let m = Model::nv12().with(|s| s.gpu_conversion = false);
    assert!(!update_async_textures(&m, (), (), (), Some(TR)));
    assert_eq!(m.events(), seq(&[&stores(false, false), &CONVERT_TYPE]));
}

#[test]
fn gpu_conversion_without_a_texrender_takes_the_plain_route() {
    let m = Model::new().with(|s| s.gpu_conversion = true);
    assert!(update_async_textures(&m, (), (), (), None));
    assert_eq!(
        m.events(),
        seq(&[
            &stores(false, false),
            &CONVERT_TYPE,
            &[E::Texture(0), E::SetImage(Some(tex(0)), 0)],
        ])
    );

    // A converted frame there: nothing.
    let m = Model::nv12();
    assert!(!update_async_textures(&m, (), (), (), None));
}

// ------------------------------------------------------- the texrender

#[test]
fn nv12_frame_draws_both_planes_through_the_texrender() {
    let m = Model::nv12();
    assert!(update_async_textures(&m, (), (), (), Some(TR)));
    assert_eq!(
        m.events(),
        seq(&[
            &stores(false, false),
            &opening(&[0, 1], c"NV12_Reverse", 4, 3),
            &inside(&[(0, Param::Image), (1, Param::Image1)], false),
            &sizes(4, 3),
            &hdr(300.0, 0),
            &vecs(),
            &closing(false, false),
        ])
    );
    m.balanced();
}

#[test]
fn texrender_uploads_and_sets_every_plane_it_has() {
    // planes 0, 2, 3 and 7: the upload reaches all eight, the images only
    // the first four
    let m = Model::nv12().with(|s| {
        s.format = video_format::I420;
        s.textures = [None; MAX_AV_PLANES];
        for p in [0, 2, 3, 7] {
            s.textures[p] = Some(tex(p));
        }
    });
    assert!(update_async_texrender(&m, (), (), (), TR));
    assert_eq!(
        m.events(),
        seq(&[
            &opening(&[0, 2, 3, 7], c"I420_Reverse", 4, 3),
            &inside(
                &[(0, Param::Image), (2, Param::Image2), (3, Param::Image3)],
                false
            ),
            &sizes(4, 3),
            &hdr(300.0, 0),
            &vecs(),
            &closing(false, false),
        ])
    );
    m.balanced();
}

#[test]
fn limited_range_frame_sets_the_range_after_the_vectors() {
    let m = Model::nv12().with(|s| s.full_range = false);
    assert!(update_async_texrender(&m, (), (), (), TR));
    let events = m.events();
    let tail = closing(true, false);
    assert_eq!(events[events.len() - tail.len()..], tail[..]);
    m.balanced();
}

#[test]
fn ten_bit_frame_renders_linear_and_restores_the_flag() {
    let m = Model::nv12().with(|s| {
        s.format = video_format::I010;
        s.textures[2] = Some(tex(2));
        s.fb_srgb = false;
    });
    assert!(update_async_texrender(&m, (), (), (), TR));
    let events = m.events();
    assert!(events.contains(&E::Technique(EFFECT, Some(c"I010_SRGB_Reverse"))));
    let begin = events
        .iter()
        .position(|e| matches!(e, E::Begin(..)))
        .unwrap();
    assert_eq!(
        events[begin + 1..begin + 3],
        [E::FbSrgb, E::EnableFbSrgb(true)]
    );
    assert!(events.ends_with(&[E::EnableFbSrgb(false), E::End(TR), E::MarkerEnd]));
    assert!(!m.s.borrow().fb_srgb);
    m.balanced();
}

#[test]
fn hdr_levels_clamp_the_hlg_peak_and_follow_the_transfer() {
    // HLG: the peak clamped to 1000 is the maximum; the getter's level is
    // hdr_lmax as it is
    let m = Model::nv12().with(|s| {
        s.trc = video_trc::HLG;
        s.peak_field = 2000.0;
        s.peak_level = 2000.0;
        s.white = 200.0;
        s.max_luminance = 4000;
    });
    assert!(update_async_texrender(&m, (), (), (), TR));
    let events = m.events();
    assert!(events.contains(&E::Technique(EFFECT, Some(c"NV12_HLG_Reverse"))));
    assert!(events.contains(&E::SetFloat(
        Param::MaximumOverSdrWhiteNits,
        bits(1000.0 / 200.0)
    )));
    assert!(events.contains(&E::HlgExponent(bits(1000.0))));
    assert!(events.contains(&E::SetFloat(Param::HdrLw, bits(4000.0))));
    assert!(events.contains(&E::SetFloat(Param::HdrLmax, bits(2000.0))));

    // PQ: 10000 nits; a peak below 1000 is kept
    let m = Model::nv12().with(|s| {
        s.trc = video_trc::PQ;
        s.peak_field = 500.0;
        s.white = 80.0;
    });
    update_async_texrender(&m, (), (), (), TR);
    let events = m.events();
    assert!(events.contains(&E::SetFloat(
        Param::MaximumOverSdrWhiteNits,
        bits(10000.0 / 80.0)
    )));
    assert!(events.contains(&E::HlgExponent(bits(500.0))));
}

#[test]
fn texrender_that_does_not_begin_draws_nothing() {
    let m = Model::nv12().with(|s| s.begins = false);
    assert!(!update_async_textures(&m, (), (), (), Some(TR)));
    assert_eq!(
        m.events(),
        seq(&[
            &stores(false, false),
            &opening(&[0, 1], c"NV12_Reverse", 4, 3),
            &[E::MarkerEnd],
        ])
    );
    m.balanced();
}

#[test]
fn full_range_rgb_through_the_texrender_has_no_technique() {
    // the C asserts, compiled out of the release builds: a NULL name
    let m = Model::new().with(|s| s.gpu_conversion = true);
    update_async_textures(&m, (), (), (), Some(TR));
    let events = m.events();
    assert!(events.contains(&E::Technique(EFFECT, None)));
    // and no plane is uploaded for a convert type none frame
    assert!(!events.iter().any(|e| matches!(e, E::SetImage(..))));
    m.balanced();
}

#[test]
fn size_uniforms_follow_the_source_size_read_after_the_upload() {
    let m = Model::nv12().with(|s| {
        s.width = 1920;
        s.height = 0;
    });
    update_async_texrender(&m, (), (), (), TR);
    let events = m.events();
    assert!(events.contains(&E::Begin(TR, 1920, 0)));
    assert!(events.contains(&E::SetFloat(Param::HeightX2I, bits(f32::INFINITY))));
    assert!(events.contains(&E::SetFloat(Param::WidthD2, bits(960.0))));
    let last_upload = events
        .iter()
        .rposition(|e| matches!(e, E::SetImage(..)))
        .unwrap();
    let width = events.iter().position(|e| *e == E::Width).unwrap();
    assert!(last_upload < width);
}

// ----------------------------------------------------------- the steps

#[test]
fn upload_raw_frame_skips_a_frame_that_needs_no_conversion() {
    let m = Model::new();
    upload_raw_frame(&m, (), ());
    assert_eq!(m.events(), CONVERT_TYPE);
}

#[test]
fn upload_raw_frame_sets_each_texture_from_its_plane() {
    let m = Model::nv12().with(|s| s.textures[5] = Some(tex(5)));
    upload_raw_frame(&m, (), ());
    assert_eq!(m.events(), uploads(&[0, 1, 5]));
}

#[test]
fn update_async_texture_is_the_same_upload() {
    let a = Model::nv12();
    let b = Model::nv12();
    assert!(update_async_texture(&a, (), (), (), Some(TR)));
    assert!(update_async_textures(&b, (), (), (), Some(TR)));
    assert_eq!(a.events(), b.events());
}
