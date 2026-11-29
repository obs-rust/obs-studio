//! Tier 1: `obs_source::async_texture_size` over a recording model of an
//! async source, its frame and the graphics calls: the frame's size,
//! format, range and transfer, the source's five stored values, its
//! textures, previous textures and texrenders, the converted sizes and
//! formats, the channel count, `async_gpu_conversion`, the context, the
//! creates and destroys, `convert_video_format()`, deinterlacing and the
//! deinterlace texture size, one access at a time, mirroring the
//! `test_source_async_texture_size` cases: an unchanged frame, each of the
//! five values changed alone, a plain frame, planar and two-plane frames
//! converted on the GPU, deinterlacing on, a texture that is not made, a
//! texrender that is not made, the channel count read before each texture,
//! and `init_gpu_conversion()` alone. The model fails a test on a create or
//! destroy outside the graphics context and a context left open.
use obs_source::async_texture_size::{
    GS_DYNAMIC, GS_ZS_NONE, Host, MAX_AV_PLANES, init_gpu_conversion, set_async_texture_size,
};
use obs_source::async_upload::{video_format, video_trc};
use obs_source::conversion_plan::gs_color_format;
use std::cell::RefCell;

/// Old textures are 100 + plane, old previous textures 200 + plane, new
/// ones 300 + the create's index; old texrenders 50 and 60, new ones 70.
const OLD_TR: u32 = 50;
const OLD_PREV_TR: u32 = 60;
const NEW_TR: u32 = 70;

fn n(plane: usize) -> u32 {
    u32::try_from(plane).unwrap()
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Event {
    FrameWidth,
    FrameHeight,
    FrameFormat,
    FrameFullRange,
    FrameTrc,
    Width,
    Height,
    Format,
    FullRange,
    Trc,
    SetWidth(u32),
    SetHeight(u32),
    SetFormat(i32),
    SetFullRange(bool),
    SetTrc(u8),
    Enter,
    Texture(usize),
    SetTexture(usize, Option<u32>),
    PrevTexture(usize),
    SetPrevTexture(usize, Option<u32>),
    TextureDestroy(Option<u32>),
    Texrender,
    PrevTexrender,
    SetTexrender(Option<u32>),
    SetPrevTexrender(Option<u32>),
    TexrenderDestroy(Option<u32>),
    ConvertVideoFormat(i32, u8),
    SetConvertWidth(usize, u32),
    SetConvertHeight(usize, u32),
    SetTextureFormat(usize, i32),
    SetChannelCount(i32),
    ChannelCount,
    ConvertWidth(usize),
    ConvertHeight(usize),
    TextureFormat(usize),
    SetGpuConversion(bool),
    TexrenderCreate(i32, i32),
    TextureCreate(u32, u32, i32, u32, u32),
    Deinterlacing,
    DeinterlaceTextureSize,
    Leave,
}

struct State {
    frame_width: u32,
    frame_height: u32,
    frame_format: i32,
    frame_full_range: bool,
    frame_trc: u8,
    width: u32,
    height: u32,
    format: i32,
    full_range: bool,
    trc: u8,
    textures: [Option<u32>; MAX_AV_PLANES],
    prev_textures: [Option<u32>; MAX_AV_PLANES],
    texrender: Option<u32>,
    prev_texrender: Option<u32>,
    convert_width: [u32; MAX_AV_PLANES],
    convert_height: [u32; MAX_AV_PLANES],
    texture_formats: [i32; MAX_AV_PLANES],
    channel_count: i32,
    gpu_conversion: Option<bool>,
    deinterlacing: bool,
    /// The create (by index) that gives NULL.
    fail_create: Option<u32>,
    fail_texrender: bool,
    /// What the frame's format reads after the first read.
    later_format: Option<i32>,
    format_reads: u32,
    /// Added to the channel count by each texture create.
    count_step: i32,
    creates: u32,
    in_context: bool,
    events: Vec<Event>,
}

struct Model {
    s: RefCell<State>,
}

impl Model {
    /// A full-range BGRA frame of 4 x 3 with an sRGB transfer, for a source
    /// whose textures are of a 2 x 2 NV12 frame: every slot and both
    /// texrenders set.
    fn new() -> Self {
        Model {
            s: RefCell::new(State {
                frame_width: 4,
                frame_height: 3,
                frame_format: video_format::BGRA,
                frame_full_range: true,
                frame_trc: video_trc::SRGB,
                width: 2,
                height: 2,
                format: video_format::NV12,
                full_range: false,
                trc: video_trc::SRGB,
                textures: core::array::from_fn(|c| Some(100 + n(c))),
                prev_textures: core::array::from_fn(|c| Some(200 + n(c))),
                texrender: Some(OLD_TR),
                prev_texrender: Some(OLD_PREV_TR),
                convert_width: [9; MAX_AV_PLANES],
                convert_height: [9; MAX_AV_PLANES],
                texture_formats: [99; MAX_AV_PLANES],
                channel_count: 2,
                gpu_conversion: None,
                deinterlacing: false,
                fail_create: None,
                fail_texrender: false,
                later_format: None,
                format_reads: 0,
                count_step: 0,
                creates: 0,
                in_context: false,
                events: Vec::new(),
            }),
        }
    }
    /// The source already holds textures of the frame's values.
    fn unchanged() -> Self {
        Self::new().with(|s| {
            s.width = s.frame_width;
            s.height = s.frame_height;
            s.format = s.frame_format;
            s.full_range = s.frame_full_range;
            s.trc = s.frame_trc;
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
    #[track_caller]
    fn in_context(&self) {
        assert!(self.s.borrow().in_context, "outside the graphics context");
    }
    #[track_caller]
    fn left(&self) {
        assert!(!self.s.borrow().in_context, "graphics context left open");
    }
}

impl Host for Model {
    type Source = ();
    type Frame = ();
    type Texture = u32;
    type Texrender = u32;
    fn frame_width(&self, (): ()) -> u32 {
        self.push(Event::FrameWidth);
        self.s.borrow().frame_width
    }
    fn frame_height(&self, (): ()) -> u32 {
        self.push(Event::FrameHeight);
        self.s.borrow().frame_height
    }
    fn frame_format(&self, (): ()) -> i32 {
        self.push(Event::FrameFormat);
        let mut s = self.s.borrow_mut();
        s.format_reads += 1;
        match s.later_format {
            Some(format) if s.format_reads > 1 => format,
            _ => s.frame_format,
        }
    }
    fn frame_full_range(&self, (): ()) -> bool {
        self.push(Event::FrameFullRange);
        self.s.borrow().frame_full_range
    }
    fn frame_trc(&self, (): ()) -> u8 {
        self.push(Event::FrameTrc);
        self.s.borrow().frame_trc
    }
    fn async_width(&self, (): ()) -> u32 {
        self.push(Event::Width);
        self.s.borrow().width
    }
    fn async_height(&self, (): ()) -> u32 {
        self.push(Event::Height);
        self.s.borrow().height
    }
    fn async_format(&self, (): ()) -> i32 {
        self.push(Event::Format);
        self.s.borrow().format
    }
    fn async_full_range(&self, (): ()) -> bool {
        self.push(Event::FullRange);
        self.s.borrow().full_range
    }
    fn async_trc(&self, (): ()) -> u8 {
        self.push(Event::Trc);
        self.s.borrow().trc
    }
    fn set_async_width(&self, (): (), width: u32) {
        self.push(Event::SetWidth(width));
        self.s.borrow_mut().width = width;
    }
    fn set_async_height(&self, (): (), height: u32) {
        self.push(Event::SetHeight(height));
        self.s.borrow_mut().height = height;
    }
    fn set_async_format(&self, (): (), format: i32) {
        self.push(Event::SetFormat(format));
        self.s.borrow_mut().format = format;
    }
    fn set_async_full_range(&self, (): (), full_range: bool) {
        self.push(Event::SetFullRange(full_range));
        self.s.borrow_mut().full_range = full_range;
    }
    fn set_async_trc(&self, (): (), trc: u8) {
        self.push(Event::SetTrc(trc));
        self.s.borrow_mut().trc = trc;
    }
    fn enter_context(&self) {
        self.left();
        self.s.borrow_mut().in_context = true;
        self.push(Event::Enter);
    }
    fn texture(&self, (): (), plane: usize) -> Option<u32> {
        self.push(Event::Texture(plane));
        self.s.borrow().textures[plane]
    }
    fn set_texture(&self, (): (), plane: usize, tex: Option<u32>) {
        self.push(Event::SetTexture(plane, tex));
        self.s.borrow_mut().textures[plane] = tex;
    }
    fn prev_texture(&self, (): (), plane: usize) -> Option<u32> {
        self.push(Event::PrevTexture(plane));
        self.s.borrow().prev_textures[plane]
    }
    fn set_prev_texture(&self, (): (), plane: usize, tex: Option<u32>) {
        self.push(Event::SetPrevTexture(plane, tex));
        self.s.borrow_mut().prev_textures[plane] = tex;
    }
    fn texture_destroy(&self, tex: Option<u32>) {
        self.in_context();
        self.push(Event::TextureDestroy(tex));
    }
    fn texrender(&self, (): ()) -> Option<u32> {
        self.push(Event::Texrender);
        self.s.borrow().texrender
    }
    fn prev_texrender(&self, (): ()) -> Option<u32> {
        self.push(Event::PrevTexrender);
        self.s.borrow().prev_texrender
    }
    fn set_texrender(&self, (): (), texrender: Option<u32>) {
        self.push(Event::SetTexrender(texrender));
        self.s.borrow_mut().texrender = texrender;
    }
    fn set_prev_texrender(&self, (): (), texrender: Option<u32>) {
        self.push(Event::SetPrevTexrender(texrender));
        self.s.borrow_mut().prev_texrender = texrender;
    }
    fn texrender_destroy(&self, texrender: Option<u32>) {
        self.in_context();
        self.push(Event::TexrenderDestroy(texrender));
    }
    fn convert_video_format(&self, format: i32, trc: u8) -> i32 {
        self.push(Event::ConvertVideoFormat(format, trc));
        // obs-internal.h's inline for the formats the model uses
        if trc == video_trc::PQ || trc == video_trc::HLG {
            return gs_color_format::RGBA16F;
        }
        match format {
            video_format::RGBA => gs_color_format::RGBA,
            video_format::BGRA => gs_color_format::BGRA,
            _ => gs_color_format::BGRX,
        }
    }
    fn set_async_convert_width(&self, (): (), channel: usize, width: u32) {
        self.push(Event::SetConvertWidth(channel, width));
        self.s.borrow_mut().convert_width[channel] = width;
    }
    fn set_async_convert_height(&self, (): (), channel: usize, height: u32) {
        self.push(Event::SetConvertHeight(channel, height));
        self.s.borrow_mut().convert_height[channel] = height;
    }
    fn set_async_texture_format(&self, (): (), channel: usize, format: i32) {
        self.push(Event::SetTextureFormat(channel, format));
        self.s.borrow_mut().texture_formats[channel] = format;
    }
    fn set_async_channel_count(&self, (): (), count: i32) {
        self.push(Event::SetChannelCount(count));
        self.s.borrow_mut().channel_count = count;
    }
    fn async_channel_count(&self, (): ()) -> i32 {
        self.push(Event::ChannelCount);
        self.s.borrow().channel_count
    }
    fn async_convert_width(&self, (): (), channel: usize) -> u32 {
        self.push(Event::ConvertWidth(channel));
        self.s.borrow().convert_width[channel]
    }
    fn async_convert_height(&self, (): (), channel: usize) -> u32 {
        self.push(Event::ConvertHeight(channel));
        self.s.borrow().convert_height[channel]
    }
    fn async_texture_format(&self, (): (), channel: usize) -> i32 {
        self.push(Event::TextureFormat(channel));
        self.s.borrow().texture_formats[channel]
    }
    fn set_async_gpu_conversion(&self, (): (), gpu_conversion: bool) {
        self.push(Event::SetGpuConversion(gpu_conversion));
        self.s.borrow_mut().gpu_conversion = Some(gpu_conversion);
    }
    fn texrender_create(&self, format: i32, zsformat: i32) -> Option<u32> {
        self.in_context();
        self.push(Event::TexrenderCreate(format, zsformat));
        (!self.s.borrow().fail_texrender).then_some(NEW_TR)
    }
    fn texture_create(
        &self,
        width: u32,
        height: u32,
        format: i32,
        levels: u32,
        flags: u32,
    ) -> Option<u32> {
        self.in_context();
        self.push(Event::TextureCreate(width, height, format, levels, flags));
        let mut s = self.s.borrow_mut();
        let index = s.creates;
        s.creates += 1;
        s.channel_count += s.count_step;
        (s.fail_create != Some(index)).then_some(300 + index)
    }
    fn deinterlacing_enabled(&self, (): ()) -> bool {
        self.push(Event::Deinterlacing);
        self.s.borrow().deinterlacing
    }
    fn set_deinterlace_texture_size(&self, (): ()) {
        self.in_context();
        self.push(Event::DeinterlaceTextureSize);
    }
    fn leave_context(&self) {
        self.in_context();
        self.s.borrow_mut().in_context = false;
        self.push(Event::Leave);
    }
}

use Event as E;

/// The convert type's three reads, then the source's and the frame's five
/// values for the compare.
fn compare_reads() -> Vec<Event> {
    vec![
        E::FrameFormat,
        E::FrameFullRange,
        E::FrameTrc,
        E::Width,
        E::Height,
        E::Format,
        E::FullRange,
        E::Trc,
        E::FrameWidth,
        E::FrameHeight,
        E::FrameFormat,
        E::FrameFullRange,
        E::FrameTrc,
    ]
}

/// The stores of the frame's values, the context, every slot's texture and
/// previous texture destroyed and NULLed, both texrenders destroyed and
/// NULLed, and the colour format of `format` and `trc`, in the C's order.
fn rebuild_start(m: &Model, format: i32, trc: u8) -> Vec<Event> {
    let s = m.s.borrow();
    let mut e = vec![
        E::FrameWidth,
        E::SetWidth(s.frame_width),
        E::FrameHeight,
        E::SetHeight(s.frame_height),
        E::FrameFormat,
        E::SetFormat(s.frame_format),
        E::FrameFullRange,
        E::SetFullRange(s.frame_full_range),
        E::FrameTrc,
        E::SetTrc(s.frame_trc),
        E::Enter,
    ];
    for c in 0..MAX_AV_PLANES {
        e.extend([
            E::Texture(c),
            E::TextureDestroy(Some(100 + n(c))),
            E::SetTexture(c, None),
            E::PrevTexture(c),
            E::TextureDestroy(Some(200 + n(c))),
            E::SetPrevTexture(c, None),
        ]);
    }
    e.extend([
        E::Texrender,
        E::TexrenderDestroy(Some(OLD_TR)),
        E::PrevTexrender,
        E::TexrenderDestroy(Some(OLD_PREV_TR)),
        E::SetTexrender(None),
        E::SetPrevTexrender(None),
        E::FrameFormat,
        E::FrameTrc,
        E::ConvertVideoFormat(format, trc),
    ]);
    e
}

/// `init_gpu_conversion()`'s reads of the frame and its stores of
/// `planes` (width, height, format).
fn init_events(planes: &[(u32, u32, i32)]) -> Vec<Event> {
    let mut e = vec![
        E::FrameFormat,
        E::FrameFullRange,
        E::FrameTrc,
        E::FrameWidth,
        E::FrameHeight,
    ];
    e.extend(
        planes
            .iter()
            .enumerate()
            .map(|(c, p)| E::SetConvertWidth(c, p.0)),
    );
    e.extend(
        planes
            .iter()
            .enumerate()
            .map(|(c, p)| E::SetConvertHeight(c, p.1)),
    );
    e.extend(
        planes
            .iter()
            .enumerate()
            .map(|(c, p)| E::SetTextureFormat(c, p.2)),
    );
    e.push(E::SetChannelCount(i32::try_from(planes.len()).unwrap()));
    e
}

/// The GPU route's texrender and one texture per plane, the count read
/// before each and once more at the end.
fn gpu_creates(format: i32, planes: &[(u32, u32, i32)]) -> Vec<Event> {
    let mut e = vec![
        E::SetGpuConversion(true),
        E::TexrenderCreate(format, GS_ZS_NONE),
        E::SetTexrender(Some(NEW_TR)),
    ];
    for (c, p) in planes.iter().enumerate() {
        e.extend([
            E::ChannelCount,
            E::ConvertWidth(c),
            E::ConvertHeight(c),
            E::TextureFormat(c),
            E::TextureCreate(p.0, p.1, p.2, 1, GS_DYNAMIC),
            E::SetTexture(c, Some(300 + n(c))),
        ]);
    }
    e.push(E::ChannelCount);
    e
}

/// The deinterlacing check, the context left, the first texture read.
fn finish(deinterlacing: bool) -> Vec<Event> {
    let mut e = vec![E::Deinterlacing];
    if deinterlacing {
        e.push(E::DeinterlaceTextureSize);
    }
    e.extend([E::Leave, E::Texture(0)]);
    e
}

// --- set_async_texture_size() --------------------------------------------

/// A frame of the values the textures were made for changes nothing: the
/// reads of the compare, true, no other call.
#[test]
fn unchanged_frame_returns_true_with_no_other_call() {
    let m = Model::unchanged();
    assert!(set_async_texture_size(&m, (), ()));
    assert_eq!(m.events(), compare_reads());
    let s = m.s.borrow();
    assert_eq!(s.textures[0], Some(100));
    assert_eq!(s.texrender, Some(OLD_TR));
    assert_eq!(s.gpu_conversion, None);
}

/// Each of the five values changed alone rebuilds the textures.
#[test]
fn each_value_changed_alone_rebuilds() {
    let changes: [fn(&mut State); 5] = [
        |s| s.width += 1,
        |s| s.height += 1,
        |s| s.format = video_format::RGBA,
        |s| s.full_range = !s.full_range,
        |s| s.trc = video_trc::DEFAULT,
    ];
    for (i, change) in changes.into_iter().enumerate() {
        let m = Model::unchanged().with(change);
        assert!(set_async_texture_size(&m, (), ()), "{i}");
        let events = m.events();
        assert!(events.contains(&E::Enter), "{i}");
        assert_eq!(m.s.borrow().gpu_conversion, Some(false), "{i}");
        m.left();
    }
}

/// Full-range BGRA needs no conversion: no GPU conversion, one dynamic
/// texture at the frame's size in convert_video_format()'s format, the
/// texrenders left NULL, true.
#[test]
fn plain_frame_makes_one_texture() {
    let m = Model::new();
    let mut want = compare_reads();
    want.extend(rebuild_start(&m, video_format::BGRA, video_trc::SRGB));
    want.extend([
        E::SetGpuConversion(false),
        E::FrameWidth,
        E::FrameHeight,
        E::TextureCreate(4, 3, gs_color_format::BGRA, 1, GS_DYNAMIC),
        E::SetTexture(0, Some(300)),
    ]);
    want.extend(finish(false));
    assert!(set_async_texture_size(&m, (), ()));
    assert_eq!(m.events(), want);
    m.left();
    let s = m.s.borrow();
    assert_eq!((s.width, s.height), (4, 3));
    assert_eq!(s.format, video_format::BGRA);
    assert!(s.full_range);
    assert_eq!(
        s.textures,
        [Some(300), None, None, None, None, None, None, None]
    );
    assert_eq!(s.prev_textures, [None; MAX_AV_PLANES]);
    assert_eq!((s.texrender, s.prev_texrender), (None, None));
    // the plain route stores no converted sizes
    assert_eq!(s.channel_count, 2);
}

/// I420 converts on the GPU: the plan's three planes stored, a texrender
/// of the colour format and a texture per plane at its size and format.
#[test]
fn planar_frame_converts_on_the_gpu() {
    let m = Model::new().with(|s| {
        s.frame_format = video_format::I420;
        s.frame_full_range = false;
        s.frame_width = 5;
        s.frame_height = 3;
    });
    let r8 = gs_color_format::R8;
    let planes = [(5, 3, r8), (3, 2, r8), (3, 2, r8)];
    let mut want = compare_reads();
    want.extend(rebuild_start(&m, video_format::I420, video_trc::SRGB));
    want.extend(init_events(&planes));
    want.extend(gpu_creates(gs_color_format::BGRX, &planes));
    want.extend(finish(false));
    assert!(set_async_texture_size(&m, (), ()));
    assert_eq!(m.events(), want);
    let s = m.s.borrow();
    assert_eq!(s.gpu_conversion, Some(true));
    assert_eq!(s.channel_count, 3);
    assert_eq!(&s.convert_width[..3], &[5, 3, 3]);
    assert_eq!(&s.convert_height[..3], &[3, 2, 2]);
    assert_eq!(&s.texture_formats[..3], &[r8, r8, r8]);
    // the channels past the plan's keep what they held
    assert_eq!(s.convert_width[3], 9);
    assert_eq!(s.texrender, Some(NEW_TR));
    assert_eq!(
        s.textures,
        [
            Some(300),
            Some(301),
            Some(302),
            None,
            None,
            None,
            None,
            None
        ]
    );
}

/// NV12's two planes: luma R8 and the half-size chroma pair R8G8.
#[test]
fn two_plane_frame_converts_on_the_gpu() {
    let m = Model::new().with(|s| {
        s.frame_format = video_format::NV12;
        s.frame_full_range = false;
    });
    let planes = [(4, 3, gs_color_format::R8), (2, 2, gs_color_format::R8G8)];
    let mut want = compare_reads();
    want.extend(rebuild_start(&m, video_format::NV12, video_trc::SRGB));
    want.extend(init_events(&planes));
    want.extend(gpu_creates(gs_color_format::BGRX, &planes));
    want.extend(finish(false));
    assert!(set_async_texture_size(&m, (), ()));
    assert_eq!(m.events(), want);
}

/// With deinterlacing on, the deinterlace texture size comes after the
/// creates, inside the context.
#[test]
fn deinterlacing_sizes_the_previous_textures() {
    let m = Model::new().with(|s| s.deinterlacing = true);
    assert!(set_async_texture_size(&m, (), ()));
    let events = m.events();
    let tail = &events[events.len() - 4..];
    assert_eq!(
        tail,
        [
            E::Deinterlacing,
            E::DeinterlaceTextureSize,
            E::Leave,
            E::Texture(0)
        ]
    );
    m.left();
}

/// A first texture that is not made returns false (the values stored all
/// the same); a later plane that is not made does not.
#[test]
fn the_result_is_whether_the_first_texture_exists() {
    let m = Model::new().with(|s| s.fail_create = Some(0));
    assert!(!set_async_texture_size(&m, (), ()));
    assert_eq!(m.s.borrow().textures[0], None);
    assert_eq!(m.s.borrow().width, 4);
    m.left();

    let m = Model::new().with(|s| {
        s.frame_format = video_format::I420;
        s.fail_create = Some(0);
    });
    assert!(!set_async_texture_size(&m, (), ()));

    let m = Model::new().with(|s| {
        s.frame_format = video_format::I420;
        s.fail_create = Some(2);
    });
    assert!(set_async_texture_size(&m, (), ()));
    assert_eq!(m.s.borrow().textures[2], None);
}

/// A texrender that is not made stays NULL; the textures are made anyway
/// and the result is still the first texture's.
#[test]
fn a_texrender_that_is_not_made_stays_null() {
    let m = Model::new().with(|s| {
        s.frame_format = video_format::NV12;
        s.fail_texrender = true;
    });
    assert!(set_async_texture_size(&m, (), ()));
    let events = m.events();
    assert!(events.contains(&E::SetTexrender(None)));
    assert!(!events.contains(&E::SetTexrender(Some(NEW_TR))));
    let s = m.s.borrow();
    assert_eq!(s.texrender, None);
    assert_eq!(s.textures[1], Some(301));
}

/// The texture loop reads async_channel_count before each texture: a count
/// that grows as the textures are made makes more of them, up to the last
/// slot.
#[test]
fn the_channel_count_is_read_before_each_texture() {
    let m = Model::new().with(|s| {
        s.frame_format = video_format::NV12;
        s.count_step = 1;
    });
    assert!(set_async_texture_size(&m, (), ()));
    let s = m.s.borrow();
    // two planes stored, the count then grows by one per texture: the loop
    // stops at MAX_AV_PLANES
    assert_eq!(s.creates, u32::try_from(MAX_AV_PLANES).unwrap());
    assert!(s.textures.iter().all(Option::is_some));
    drop(s);
    let counts = m.events().iter().filter(|e| **e == E::ChannelCount).count();
    assert_eq!(counts, MAX_AV_PLANES + 1);
}

/// The PQ and HLG transfers make the plain texture RGBA16F.
#[test]
fn the_colour_format_follows_the_transfer() {
    for trc in [video_trc::PQ, video_trc::HLG] {
        let m = Model::new().with(|s| s.frame_trc = trc);
        assert!(set_async_texture_size(&m, (), ()));
        let events = m.events();
        assert!(events.contains(&E::ConvertVideoFormat(video_format::BGRA, trc)));
        assert!(events.contains(&E::TextureCreate(
            4,
            3,
            gs_color_format::RGBA16F,
            1,
            GS_DYNAMIC
        )));
        assert_eq!(m.s.borrow().trc, trc);
    }
}

/// NULL textures and texrenders are destroyed as NULL, as the C passes
/// them.
#[test]
fn null_slots_are_destroyed_as_null() {
    let m = Model::new().with(|s| {
        s.textures = [None; MAX_AV_PLANES];
        s.prev_textures = [None; MAX_AV_PLANES];
        s.texrender = None;
        s.prev_texrender = None;
    });
    assert!(set_async_texture_size(&m, (), ()));
    let events = m.events();
    let destroys = events
        .iter()
        .filter(|e| **e == E::TextureDestroy(None))
        .count();
    assert_eq!(destroys, 2 * MAX_AV_PLANES);
    let texrenders = events
        .iter()
        .filter(|e| **e == E::TexrenderDestroy(None))
        .count();
    assert_eq!(texrenders, 2);
}

// --- init_gpu_conversion() -----------------------------------------------

/// A frame that needs no conversion stores nothing and returns false (the
/// C's assert is compiled out of release builds).
#[test]
fn init_gpu_conversion_of_a_plain_frame_returns_false() {
    let m = Model::new();
    assert!(!init_gpu_conversion(&m, (), ()));
    assert_eq!(
        m.events(),
        [
            E::FrameFormat,
            E::FrameFullRange,
            E::FrameTrc,
            E::FrameWidth,
            E::FrameHeight
        ]
    );
    assert_eq!(m.s.borrow().channel_count, 2);
}

/// I444 with alpha (YUVA): four full-size R8 planes, widths, then heights,
/// then formats, then the count.
#[test]
fn init_gpu_conversion_stores_the_plan() {
    let m = Model::new().with(|s| {
        s.frame_format = video_format::YUVA;
        s.frame_width = 7;
        s.frame_height = 5;
    });
    assert!(init_gpu_conversion(&m, (), ()));
    let r8 = gs_color_format::R8;
    assert_eq!(m.events(), init_events(&[(7, 5, r8); 4]));
    let s = m.s.borrow();
    assert_eq!(s.channel_count, 4);
    assert_eq!(&s.convert_width[..4], &[7; 4]);
    assert_eq!(&s.convert_height[..4], &[5; 4]);
}

/// A GPU-converted frame whose second plan says it needs no conversion (the
/// frame changed between the reads) takes the plain route.
#[test]
fn a_failed_init_takes_the_plain_route() {
    // the frame's format reads I420 for the convert type and BGRA after
    let m = Model::new().with(|s| {
        s.frame_format = video_format::I420;
        s.later_format = Some(video_format::BGRA);
    });
    assert!(set_async_texture_size(&m, (), ()));
    let events = m.events();
    // init_gpu_conversion() ran (its five reads) and stored nothing
    assert!(!events.iter().any(|e| matches!(e, E::SetChannelCount(_))));
    assert!(events.contains(&E::SetGpuConversion(false)));
    assert!(!events.iter().any(|e| matches!(e, E::TexrenderCreate(..))));
    assert!(events.contains(&E::TextureCreate(
        4,
        3,
        gs_color_format::BGRA,
        1,
        GS_DYNAMIC
    )));
}
