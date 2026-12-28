//! Tier 3: the original C `set_async_texture_size()`
//! (`source_async_texture_size.c`, the extracted file compiled renamed,
//! with `init_gpu_conversion()` and `get_convert_type()`, and the oracle's
//! original upload decisions and conversion plan) against the Rust export,
//! each side on its own real-layout source, frame, graphics, textures and
//! texrenders set up the same way. Both go through the oracle's stand-ins
//! for the graphics context's enter and leave, the texture and texrender
//! destroys and creates and the deinterlace texture size (the Rust side
//! through the production adapters), over a stand-in core holding the
//! graphics, so one log holds every call in order with its arguments and
//! whether the context is entered; with the clobber bits the stand-ins also
//! switch the frame's format, grow it, move its transfer and range, move the
//! converted sizes, formats and channel count, toggle the deinterlace mode
//! and repoint or clear the first texture mid-call, so a value read out of
//! place shows. The return, the log, the fields, the frame and every other
//! byte of the source and frame must match over a grid of formats, ranges,
//! transfers, stored values (unchanged and each changed alone), texture and
//! texrender slots, deinterlacing, failed creates and clobbers, and a
//! proptest. Thirteen mutants, built on the same adapters and the same safe
//! core, must not match. No exclusions; the one intentional difference (a
//! channel count past `MAX_AV_PLANES` stops the loop) is never reached: the
//! plan stores at most four and the clobbers only lower it.
use core::cell::Cell;
use core::ffi::c_void;
use core::ptr::NonNull;
use obs_source::async_texture_size::{self, Host, MAX_AV_PLANES};
use obs_source::async_upload::{video_format, video_trc};
use obs_source::ffi::source_async_texture_size as rust;
use proptest::prelude::*;

const EVENTS: usize = 96;

/// `OBS_DEINTERLACE_MODE_DISABLE` and `_BLEND`.
const DEINTERLACE_DISABLE: i32 = 0;
const DEINTERLACE_BLEND: i32 = 3;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct Spec {
    frame_width: u32,
    frame_height: u32,
    frame_format: i32,
    format2: i32,
    width: u32,
    height: u32,
    format: i32,
    tex: [i32; MAX_AV_PLANES],
    prev: [i32; MAX_AV_PLANES],
    texrender: i32,
    prev_texrender: i32,
    convert_width: [u32; MAX_AV_PLANES],
    convert_height: [u32; MAX_AV_PLANES],
    texture_formats: [i32; MAX_AV_PLANES],
    channel_count: i32,
    deinterlace_mode: i32,
    fail_tex: u32,
    clobber: u32,
    frame_trc: u8,
    trc: u8,
    frame_full_range: bool,
    full_range: bool,
    gpu_conversion: bool,
    fail_texrender: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RawEvent {
    kind: u32,
    state: i32,
    a: i64,
    b: i64,
    c: i64,
    d: i64,
}

#[repr(C)]
struct Log {
    events: u32,
    event: [RawEvent; EVENTS],
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Outcome {
    tex: [i32; MAX_AV_PLANES],
    prev: [i32; MAX_AV_PLANES],
    texrender: i32,
    prev_texrender: i32,
    convert_width: [u32; MAX_AV_PLANES],
    convert_height: [u32; MAX_AV_PLANES],
    texture_formats: [i32; MAX_AV_PLANES],
    channel_count: i32,
    width: u32,
    height: u32,
    format: i32,
    deinterlace_mode: i32,
    state: i32,
    frame_width: u32,
    frame_height: u32,
    frame_format: i32,
    trc: u8,
    frame_trc: u8,
    full_range: bool,
    frame_full_range: bool,
    gpu_conversion: bool,
}

unsafe extern "C" {
    fn oracle_ats_new(spec: *const Spec, side: i32) -> *mut c_void;
    fn oracle_ats_free(side: i32);
    fn oracle_ats_watch(side: i32);
    fn oracle_ats_log(out: *mut Log);
    fn oracle_ats_frame(side: i32) -> *const c_void;
    fn oracle_ats_result(side: i32, out: *mut Outcome);
    fn oracle_ats_same() -> bool;
    fn oracle_ats_events() -> usize;
    fn oracle_ats_run() -> bool;

    fn obs_source_async_texture_size_frame_width(frame: *const c_void) -> u32;
    fn obs_source_async_texture_size_frame_height(frame: *const c_void) -> u32;
    fn obs_source_async_texture_size_frame_format(frame: *const c_void) -> i32;
    fn obs_source_async_texture_size_frame_full_range(frame: *const c_void) -> bool;
    fn obs_source_async_texture_size_frame_trc(frame: *const c_void) -> u8;
    fn obs_source_async_texture_size_width(source: *const c_void) -> u32;
    fn obs_source_async_texture_size_height(source: *const c_void) -> u32;
    fn obs_source_async_texture_size_format(source: *const c_void) -> i32;
    fn obs_source_async_texture_size_full_range(source: *const c_void) -> bool;
    fn obs_source_async_texture_size_trc(source: *const c_void) -> u8;
    fn obs_source_async_texture_size_width_field(source: *mut c_void) -> *mut u32;
    fn obs_source_async_texture_size_height_field(source: *mut c_void) -> *mut u32;
    fn obs_source_async_texture_size_set_format(source: *mut c_void, format: i32);
    fn obs_source_async_texture_size_set_full_range(source: *mut c_void, full_range: bool);
    fn obs_source_async_texture_size_set_trc(source: *mut c_void, trc: u8);
    fn obs_source_async_texture_size_enter_context();
    fn obs_source_async_texture_size_leave_context();
    fn obs_source_async_texture_size_texture(source: *const c_void, plane: usize) -> *mut c_void;
    fn obs_source_async_texture_size_set_texture(
        source: *mut c_void,
        plane: usize,
        tex: *mut c_void,
    );
    fn obs_source_async_texture_size_prev_texture(
        source: *const c_void,
        plane: usize,
    ) -> *mut c_void;
    fn obs_source_async_texture_size_set_prev_texture(
        source: *mut c_void,
        plane: usize,
        tex: *mut c_void,
    );
    fn obs_source_async_texture_size_texture_destroy(tex: *mut c_void);
    fn obs_source_async_texture_size_texrender(source: *const c_void) -> *mut c_void;
    fn obs_source_async_texture_size_prev_texrender(source: *const c_void) -> *mut c_void;
    fn obs_source_async_texture_size_set_texrender(source: *mut c_void, texrender: *mut c_void);
    fn obs_source_async_texture_size_set_prev_texrender(
        source: *mut c_void,
        texrender: *mut c_void,
    );
    fn obs_source_async_texture_size_texrender_destroy(texrender: *mut c_void);
    fn obs_source_async_texture_size_convert_video_format(format: i32, trc: u8) -> i32;
    fn obs_source_async_texture_size_set_convert_width(
        source: *mut c_void,
        channel: usize,
        width: u32,
    );
    fn obs_source_async_texture_size_set_convert_height(
        source: *mut c_void,
        channel: usize,
        height: u32,
    );
    fn obs_source_async_texture_size_set_texture_format(
        source: *mut c_void,
        channel: usize,
        format: i32,
    );
    fn obs_source_async_texture_size_set_channel_count(source: *mut c_void, count: i32);
    fn obs_source_async_texture_size_channel_count(source: *const c_void) -> i32;
    fn obs_source_async_texture_size_convert_width(source: *const c_void, channel: usize) -> u32;
    fn obs_source_async_texture_size_convert_height(source: *const c_void, channel: usize) -> u32;
    fn obs_source_async_texture_size_texture_format(source: *const c_void, channel: usize) -> i32;
    fn obs_source_async_texture_size_set_gpu_conversion(source: *mut c_void, gpu_conversion: bool);
    fn obs_source_async_texture_size_texrender_create(format: i32, zsformat: i32) -> *mut c_void;
    fn obs_source_async_texture_size_texture_create(
        width: u32,
        height: u32,
        format: i32,
        levels: u32,
        flags: u32,
    ) -> *mut c_void;
    fn obs_source_async_texture_size_deinterlacing_enabled(source: *const c_void) -> bool;
    fn obs_source_async_texture_size_deinterlace_texture_size(source: *mut c_void);
}

/// The export's core on the adapters, with one change each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mutant {
    /// `async_width` reads one more: an unchanged frame rebuilds.
    UnchangedRebuilds,
    /// `async_trc` is not stored.
    TrcNotStored,
    /// The frame's format is read once and kept.
    FormatCached,
    /// The frame's size is read once and kept.
    SizeCached,
    /// The frame's transfer is read once and kept.
    TrcCached,
    /// The previous textures are never destroyed.
    PrevNotDestroyed,
    /// The previous texrender is not set NULL.
    PrevTexrenderKept,
    /// `async_gpu_conversion` is not stored.
    GpuConversionNotStored,
    /// The converted widths are those the plan stored, not re-read.
    ConvertWidthCached,
    /// The texrender has a depth buffer.
    TexrenderWithDepth,
    /// The textures are not dynamic.
    NotDynamic,
    /// Deinterlacing is never enabled.
    DeinterlaceIgnored,
    /// The result is the first texture the core stored.
    FirstTextureCached,
}

const MUTANTS: [Mutant; 13] = [
    Mutant::UnchangedRebuilds,
    Mutant::TrcNotStored,
    Mutant::FormatCached,
    Mutant::SizeCached,
    Mutant::TrcCached,
    Mutant::PrevNotDestroyed,
    Mutant::PrevTexrenderKept,
    Mutant::GpuConversionNotStored,
    Mutant::ConvertWidthCached,
    Mutant::TexrenderWithDepth,
    Mutant::NotDynamic,
    Mutant::DeinterlaceIgnored,
    Mutant::FirstTextureCached,
];

#[derive(Debug, Clone, Copy)]
enum Side {
    C,
    Rust,
    Mutant(Mutant),
}

#[derive(Clone, Copy)]
struct Src(*mut c_void);

#[derive(Clone, Copy)]
struct Fr(*const c_void);

#[derive(Clone, Copy)]
struct Tex(NonNull<c_void>);

fn ptr(t: Option<Tex>) -> *mut c_void {
    t.map_or(core::ptr::null_mut(), |t| t.0.as_ptr())
}

struct MutantHost {
    mutant: Mutant,
    format: Cell<Option<i32>>,
    size: Cell<Option<(u32, u32)>>,
    trc: Cell<Option<u8>>,
    convert_width: Cell<[Option<u32>; MAX_AV_PLANES]>,
    first: Cell<Option<Option<Tex>>>,
}

impl MutantHost {
    fn new(mutant: Mutant) -> Self {
        MutantHost {
            mutant,
            format: Cell::new(None),
            size: Cell::new(None),
            trc: Cell::new(None),
            convert_width: Cell::new([None; MAX_AV_PLANES]),
            first: Cell::new(None),
        }
    }
    fn is(&self, m: Mutant) -> bool {
        self.mutant == m
    }
}

// SAFETY (every call): the oracle's live source and frame and the pointers
// its stand-ins gave, called as the core calls the production host.
impl Host for MutantHost {
    type Source = Src;
    type Frame = Fr;
    type Texture = Tex;
    type Texrender = Tex;
    fn frame_width(&self, f: Fr) -> u32 {
        if self.is(Mutant::SizeCached)
            && let Some((w, _)) = self.size.get()
        {
            return w;
        }
        let w = unsafe { obs_source_async_texture_size_frame_width(f.0) };
        let h = unsafe { obs_source_async_texture_size_frame_height(f.0) };
        if self.size.get().is_none() {
            self.size.set(Some((w, h)));
        }
        w
    }
    fn frame_height(&self, f: Fr) -> u32 {
        if self.is(Mutant::SizeCached)
            && let Some((_, h)) = self.size.get()
        {
            return h;
        }
        unsafe { obs_source_async_texture_size_frame_height(f.0) }
    }
    fn frame_format(&self, f: Fr) -> i32 {
        if self.is(Mutant::FormatCached)
            && let Some(format) = self.format.get()
        {
            return format;
        }
        let format = unsafe { obs_source_async_texture_size_frame_format(f.0) };
        self.format.set(Some(format));
        format
    }
    fn frame_full_range(&self, f: Fr) -> bool {
        unsafe { obs_source_async_texture_size_frame_full_range(f.0) }
    }
    fn frame_trc(&self, f: Fr) -> u8 {
        if self.is(Mutant::TrcCached)
            && let Some(trc) = self.trc.get()
        {
            return trc;
        }
        let trc = unsafe { obs_source_async_texture_size_frame_trc(f.0) };
        self.trc.set(Some(trc));
        trc
    }
    fn async_width(&self, s: Src) -> u32 {
        let w = unsafe { obs_source_async_texture_size_width(s.0) };
        if self.is(Mutant::UnchangedRebuilds) {
            return w.wrapping_add(1);
        }
        w
    }
    fn async_height(&self, s: Src) -> u32 {
        unsafe { obs_source_async_texture_size_height(s.0) }
    }
    fn async_format(&self, s: Src) -> i32 {
        unsafe { obs_source_async_texture_size_format(s.0) }
    }
    fn async_full_range(&self, s: Src) -> bool {
        unsafe { obs_source_async_texture_size_full_range(s.0) }
    }
    fn async_trc(&self, s: Src) -> u8 {
        unsafe { obs_source_async_texture_size_trc(s.0) }
    }
    fn set_async_width(&self, s: Src, width: u32) {
        unsafe { *obs_source_async_texture_size_width_field(s.0) = width }
    }
    fn set_async_height(&self, s: Src, height: u32) {
        unsafe { *obs_source_async_texture_size_height_field(s.0) = height }
    }
    fn set_async_format(&self, s: Src, format: i32) {
        unsafe { obs_source_async_texture_size_set_format(s.0, format) }
    }
    fn set_async_full_range(&self, s: Src, full_range: bool) {
        unsafe { obs_source_async_texture_size_set_full_range(s.0, full_range) }
    }
    fn set_async_trc(&self, s: Src, trc: u8) {
        if !self.is(Mutant::TrcNotStored) {
            unsafe { obs_source_async_texture_size_set_trc(s.0, trc) }
        }
    }
    fn enter_context(&self) {
        unsafe { obs_source_async_texture_size_enter_context() }
    }
    fn texture(&self, s: Src, plane: usize) -> Option<Tex> {
        if self.is(Mutant::FirstTextureCached)
            && plane == 0
            && let Some(first) = self.first.get()
        {
            return first;
        }
        NonNull::new(unsafe { obs_source_async_texture_size_texture(s.0, plane) }).map(Tex)
    }
    fn set_texture(&self, s: Src, plane: usize, tex: Option<Tex>) {
        if plane == 0 && tex.is_some() {
            self.first.set(Some(tex));
        }
        unsafe { obs_source_async_texture_size_set_texture(s.0, plane, ptr(tex)) }
    }
    fn prev_texture(&self, s: Src, plane: usize) -> Option<Tex> {
        if self.is(Mutant::PrevNotDestroyed) {
            return None;
        }
        NonNull::new(unsafe { obs_source_async_texture_size_prev_texture(s.0, plane) }).map(Tex)
    }
    fn set_prev_texture(&self, s: Src, plane: usize, tex: Option<Tex>) {
        unsafe { obs_source_async_texture_size_set_prev_texture(s.0, plane, ptr(tex)) }
    }
    fn texture_destroy(&self, tex: Option<Tex>) {
        unsafe { obs_source_async_texture_size_texture_destroy(ptr(tex)) }
    }
    fn texrender(&self, s: Src) -> Option<Tex> {
        NonNull::new(unsafe { obs_source_async_texture_size_texrender(s.0) }).map(Tex)
    }
    fn prev_texrender(&self, s: Src) -> Option<Tex> {
        NonNull::new(unsafe { obs_source_async_texture_size_prev_texrender(s.0) }).map(Tex)
    }
    fn set_texrender(&self, s: Src, texrender: Option<Tex>) {
        unsafe { obs_source_async_texture_size_set_texrender(s.0, ptr(texrender)) }
    }
    fn set_prev_texrender(&self, s: Src, texrender: Option<Tex>) {
        if !self.is(Mutant::PrevTexrenderKept) {
            unsafe { obs_source_async_texture_size_set_prev_texrender(s.0, ptr(texrender)) }
        }
    }
    fn texrender_destroy(&self, texrender: Option<Tex>) {
        unsafe { obs_source_async_texture_size_texrender_destroy(ptr(texrender)) }
    }
    fn convert_video_format(&self, format: i32, trc: u8) -> i32 {
        unsafe { obs_source_async_texture_size_convert_video_format(format, trc) }
    }
    fn set_async_convert_width(&self, s: Src, channel: usize, width: u32) {
        let mut cached = self.convert_width.get();
        cached[channel] = Some(width);
        self.convert_width.set(cached);
        unsafe { obs_source_async_texture_size_set_convert_width(s.0, channel, width) }
    }
    fn set_async_convert_height(&self, s: Src, channel: usize, height: u32) {
        unsafe { obs_source_async_texture_size_set_convert_height(s.0, channel, height) }
    }
    fn set_async_texture_format(&self, s: Src, channel: usize, format: i32) {
        unsafe { obs_source_async_texture_size_set_texture_format(s.0, channel, format) }
    }
    fn set_async_channel_count(&self, s: Src, count: i32) {
        unsafe { obs_source_async_texture_size_set_channel_count(s.0, count) }
    }
    fn async_channel_count(&self, s: Src) -> i32 {
        unsafe { obs_source_async_texture_size_channel_count(s.0) }
    }
    fn async_convert_width(&self, s: Src, channel: usize) -> u32 {
        if self.is(Mutant::ConvertWidthCached)
            && let Some(width) = self.convert_width.get()[channel]
        {
            return width;
        }
        unsafe { obs_source_async_texture_size_convert_width(s.0, channel) }
    }
    fn async_convert_height(&self, s: Src, channel: usize) -> u32 {
        unsafe { obs_source_async_texture_size_convert_height(s.0, channel) }
    }
    fn async_texture_format(&self, s: Src, channel: usize) -> i32 {
        unsafe { obs_source_async_texture_size_texture_format(s.0, channel) }
    }
    fn set_async_gpu_conversion(&self, s: Src, gpu_conversion: bool) {
        if !self.is(Mutant::GpuConversionNotStored) {
            unsafe { obs_source_async_texture_size_set_gpu_conversion(s.0, gpu_conversion) }
        }
    }
    fn texrender_create(&self, format: i32, zsformat: i32) -> Option<Tex> {
        let zsformat = if self.is(Mutant::TexrenderWithDepth) {
            1
        } else {
            zsformat
        };
        NonNull::new(unsafe { obs_source_async_texture_size_texrender_create(format, zsformat) })
            .map(Tex)
    }
    fn texture_create(
        &self,
        width: u32,
        height: u32,
        format: i32,
        levels: u32,
        flags: u32,
    ) -> Option<Tex> {
        let flags = if self.is(Mutant::NotDynamic) {
            0
        } else {
            flags
        };
        NonNull::new(unsafe {
            obs_source_async_texture_size_texture_create(width, height, format, levels, flags)
        })
        .map(Tex)
    }
    fn deinterlacing_enabled(&self, s: Src) -> bool {
        if self.is(Mutant::DeinterlaceIgnored) {
            return false;
        }
        unsafe { obs_source_async_texture_size_deinterlacing_enabled(s.0) }
    }
    fn set_deinterlace_texture_size(&self, s: Src) {
        unsafe { obs_source_async_texture_size_deinterlace_texture_size(s.0) }
    }
    fn leave_context(&self) {
        unsafe { obs_source_async_texture_size_leave_context() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Run {
    result: bool,
    outcome: Outcome,
    log: Vec<RawEvent>,
}

fn take_log() -> Vec<RawEvent> {
    let mut log = Box::new(Log {
        events: 0,
        event: [RawEvent {
            kind: 0,
            state: 0,
            a: 0,
            b: 0,
            c: 0,
            d: 0,
        }; EVENTS],
    });
    unsafe { oracle_ats_log(&mut *log) };
    let n = usize::try_from(log.events).unwrap().min(EVENTS);
    log.event[..n].to_vec()
}

fn outcome(side: i32) -> Outcome {
    let mut out = Outcome {
        tex: [0; MAX_AV_PLANES],
        prev: [0; MAX_AV_PLANES],
        texrender: 0,
        prev_texrender: 0,
        convert_width: [0; MAX_AV_PLANES],
        convert_height: [0; MAX_AV_PLANES],
        texture_formats: [0; MAX_AV_PLANES],
        channel_count: 0,
        width: 0,
        height: 0,
        format: 0,
        deinterlace_mode: 0,
        state: 0,
        frame_width: 0,
        frame_height: 0,
        frame_format: 0,
        trc: 0,
        frame_trc: 0,
        full_range: false,
        frame_full_range: false,
        gpu_conversion: false,
    };
    unsafe { oracle_ats_result(side, &mut out) };
    out
}

/// One rebuild by `side` on its own source (side 0 for the C, 1 for the
/// others), the source left for [`compare`].
fn rebuild(spec: &Spec, side: Side) -> Run {
    let k = i32::from(!matches!(side, Side::C));
    let source = unsafe { oracle_ats_new(spec, k) };
    unsafe { oracle_ats_watch(k) };
    let frame = unsafe { oracle_ats_frame(k) };
    let result = match side {
        Side::C => unsafe { oracle_ats_run() },
        Side::Rust => unsafe { rust::set_async_texture_size(source, frame) },
        Side::Mutant(mutant) => async_texture_size::set_async_texture_size(
            &MutantHost::new(mutant),
            Src(source),
            Fr(frame),
        ),
    };
    Run {
        result,
        outcome: outcome(k),
        log: take_log(),
    }
}

/// The C and `side` over `spec`: both runs, and whether the two sources
/// and frames are byte for byte the same.
fn compare(spec: &Spec, side: Side) -> (Run, Run, bool) {
    let c = rebuild(spec, Side::C);
    let other = rebuild(spec, side);
    let same = unsafe { oracle_ats_same() };
    unsafe {
        oracle_ats_free(0);
        oracle_ats_free(1);
    }
    (c, other, same)
}

fn matches(spec: &Spec, side: Side) -> bool {
    let (c, other, same) = compare(spec, side);
    c == other && same
}

// ---------------------------------------------------------------- cases

/// A limited range NV12 frame of 1920 x 1080 with an sRGB transfer, for a
/// source holding textures of another size: every slot and both
/// texrenders set, no deinterlacing.
fn spec() -> Spec {
    Spec {
        frame_width: 1920,
        frame_height: 1080,
        frame_format: video_format::NV12,
        format2: video_format::BGRA,
        width: 1280,
        height: 720,
        format: video_format::NV12,
        tex: core::array::from_fn(|c| i32::try_from(c).unwrap()),
        prev: core::array::from_fn(|c| 8 + i32::try_from(c).unwrap()),
        texrender: 0,
        prev_texrender: 1,
        convert_width: [33; MAX_AV_PLANES],
        convert_height: [44; MAX_AV_PLANES],
        texture_formats: [7; MAX_AV_PLANES],
        channel_count: 2,
        deinterlace_mode: DEINTERLACE_DISABLE,
        fail_tex: 0,
        clobber: 0,
        frame_trc: video_trc::SRGB,
        trc: video_trc::SRGB,
        frame_full_range: false,
        full_range: false,
        gpu_conversion: true,
        fail_texrender: false,
    }
}

const CLOBBERS: [u32; 9] = [0, 1, 2, 4, 8, 16, 32, 64, 127];

const FORMATS: [i32; 8] = [
    video_format::BGRA,
    video_format::RGBA,
    video_format::NV12,
    video_format::I420,
    video_format::I010,
    video_format::Y800,
    video_format::YUVA,
    video_format::P216,
];

/// Visits every case of the grid with its index, built one at a time;
/// `visit` returns false to stop.
fn for_each_case(mut visit: impl FnMut(u64, &Spec) -> bool) {
    let mut index = 0_u64;
    for format in FORMATS {
        for full_range in [true, false] {
            for trc in [video_trc::SRGB, video_trc::PQ] {
                // 0: unchanged; 1 to 5: one value changed; 6: all
                for stored in 0..7 {
                    for slots in 0..3 {
                        for deinterlace in [DEINTERLACE_DISABLE, DEINTERLACE_BLEND] {
                            for fail in 0..3_u32 {
                                for clobber in CLOBBERS {
                                    let mut s = spec();
                                    s.frame_format = format;
                                    s.format2 = if format == video_format::BGRA {
                                        video_format::I420
                                    } else {
                                        video_format::BGRA
                                    };
                                    s.frame_full_range = full_range;
                                    s.frame_trc = trc;
                                    s.width = s.frame_width;
                                    s.height = s.frame_height;
                                    s.format = format;
                                    s.full_range = full_range;
                                    s.trc = trc;
                                    match stored {
                                        1 => s.width = 640,
                                        2 => s.height = 480,
                                        3 => s.format = video_format::I444,
                                        4 => s.full_range = !full_range,
                                        5 => s.trc = video_trc::HLG,
                                        6 => {
                                            s.width = 0;
                                            s.height = 0;
                                            s.format = video_format::NONE;
                                            s.trc = video_trc::DEFAULT;
                                        }
                                        _ => {}
                                    }
                                    match slots {
                                        // every slot NULL
                                        1 => {
                                            s.tex = [-1; MAX_AV_PLANES];
                                            s.prev = [-1; MAX_AV_PLANES];
                                            s.texrender = -1;
                                            s.prev_texrender = -1;
                                        }
                                        // every other one
                                        2 => {
                                            for c in (1..MAX_AV_PLANES).step_by(2) {
                                                s.tex[c] = -1;
                                            }
                                            for c in (0..MAX_AV_PLANES).step_by(2) {
                                                s.prev[c] = -1;
                                            }
                                            s.prev_texrender = -1;
                                        }
                                        _ => {}
                                    }
                                    s.deinterlace_mode = deinterlace;
                                    match fail {
                                        1 => s.fail_tex = 1,
                                        2 => {
                                            s.fail_tex = 2;
                                            s.fail_texrender = true;
                                        }
                                        _ => {}
                                    }
                                    s.clobber = clobber;
                                    // cheap variety from the index
                                    s.gpu_conversion = index.is_multiple_of(3);
                                    s.channel_count = i32::try_from(index % 5).unwrap();
                                    if index.is_multiple_of(7) {
                                        s.frame_width = 1;
                                        s.frame_height = 1;
                                        if stored == 0 {
                                            s.width = 1;
                                            s.height = 1;
                                        }
                                    }
                                    if !visit(index, &s) {
                                        return;
                                    }
                                    index += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Whether the parity level runs case `index`: the cases without a clobber
/// always, the rest sampled.
fn sampled(index: u64, s: &Spec) -> bool {
    s.clobber == 0 || obs_c_oracle::parity::keep(index)
}

#[test]
fn the_oracle_logs_the_events_the_test_mirrors() {
    assert_eq!(unsafe { oracle_ats_events() }, EVENTS);
}

#[test]
fn matches_c_over_the_grid() {
    let mut ran = 0_u32;
    for_each_case(|index, s| {
        if sampled(index, s) {
            let (c, r, same) = compare(s, Side::Rust);
            assert_eq!(c, r, "{s:?}");
            assert!(same, "bytes differ: {s:?}");
            ran += 1;
        }
        true
    });
    assert!(ran > 0);
}

/// The log of a limited range NV12 frame converted on the GPU, the
/// deinterlacing on: every call, its arguments and the context, in the C's
/// order.
#[test]
fn the_logs_see_every_call_in_order() {
    let mut s = spec();
    s.deinterlace_mode = DEINTERLACE_BLEND;
    let (c, r, same) = compare(&s, Side::Rust);
    assert_eq!(c, r);
    assert!(same);
    assert!(c.result);
    let kinds: Vec<u32> = c.log.iter().map(|e| e.kind).collect();
    // enter, sixteen texture destroys, two texrender destroys, the
    // texrender, two textures, the deinterlace texture size, leave
    let mut want = vec![1];
    want.extend([3; 16]);
    want.extend([4, 4, 5, 6, 6, 7, 2]);
    assert_eq!(kinds, want);
    let e = &c.log;
    // the side's own graphics, then each slot's texture and previous
    // texture in turn, the texrender and then the previous one
    assert_eq!((e[0].a, e[0].state), (0, 0));
    for c in 0..8 {
        assert_eq!(e[1 + 2 * c].a, i64::try_from(c).unwrap());
        assert_eq!(e[2 + 2 * c].a, 8 + i64::try_from(c).unwrap());
        assert_eq!(e[1 + 2 * c].state, 1);
    }
    assert_eq!((e[17].a, e[18].a), (0, 1));
    // the texrender: BGRX (convert_video_format() of NV12, sRGB),
    // GS_ZS_NONE
    assert_eq!((e[19].a, e[19].b), (4, 0));
    // luma 1920 x 1080 R8, chroma 960 x 540 R8G8, one level, dynamic, no
    // data
    assert_eq!(
        (e[20].a, e[20].b, e[20].c, e[20].d),
        ((1920 << 32) | 1080, 2, 1, 4)
    );
    assert_eq!(
        (e[21].a, e[21].b, e[21].c, e[21].d),
        ((960 << 32) | 540, 18, 1, 4)
    );
    assert_eq!((e[22].a, e[22].state), (0, 1));
    assert_eq!(e[23].state, 0);
    let o = c.outcome;
    assert_eq!(o.tex, [16, 17, -1, -1, -1, -1, -1, -1]);
    assert_eq!(o.prev, [-1; MAX_AV_PLANES]);
    assert_eq!((o.texrender, o.prev_texrender), (2, -1));
    assert_eq!((o.width, o.height, o.channel_count), (1920, 1080, 2));
    assert_eq!(&o.convert_width[..3], &[1920, 960, 33]);
    assert!(o.gpu_conversion);
}

/// An unchanged frame: no call at all, true, nothing moved.
#[test]
fn an_unchanged_frame_calls_nothing() {
    let mut s = spec();
    s.width = s.frame_width;
    s.height = s.frame_height;
    let (c, r, same) = compare(&s, Side::Rust);
    assert_eq!(c, r);
    assert!(same);
    assert!(c.result);
    assert!(c.log.is_empty());
    assert_eq!(c.outcome.tex[1], 1);
}

#[test]
fn rejects_the_mutants() {
    for mutant in MUTANTS {
        let mut caught = false;
        for_each_case(|_, s| {
            caught = !matches(s, Side::Mutant(mutant));
            !caught
        });
        assert!(caught, "{mutant:?} survives");
    }
}

fn any_token(n: i32) -> impl Strategy<Value = i32> {
    prop_oneof![Just(-1), 0..n]
}

fn any_spec() -> impl Strategy<Value = Spec> {
    (
        (
            any::<(u32, u32)>(),
            -1..27_i32,
            -1..27_i32,
            any::<(u32, u32)>(),
            -1..27_i32,
            prop_oneof![Just(DEINTERLACE_DISABLE), 0..8_i32],
        ),
        (
            proptest::array::uniform8(any_token(16)),
            proptest::array::uniform8(any_token(16)),
            any_token(2),
            any_token(2),
            proptest::array::uniform8(any::<u32>()),
            proptest::array::uniform8(any::<u32>()),
        ),
        (
            proptest::array::uniform8(0..30_i32),
            0..9_i32,
            any::<u32>(),
            0..128_u32,
            (0..5_u8, 0..5_u8),
            any::<[bool; 4]>(),
        ),
    )
        .prop_map(
            |(
                ((frame_width, frame_height), frame_format, format2, (width, height), format, mode),
                (tex, prev, texrender, prev_texrender, convert_width, convert_height),
                (texture_formats, channel_count, fail_tex, clobber, (frame_trc, trc), b),
            )| Spec {
                // small sizes often, so the compare can match
                frame_width: frame_width % 5,
                frame_height: frame_height % 5,
                frame_format,
                format2,
                width: width % 5,
                height: height % 5,
                format,
                tex,
                prev,
                texrender,
                prev_texrender,
                convert_width,
                convert_height,
                texture_formats,
                channel_count,
                deinterlace_mode: mode,
                fail_tex,
                clobber,
                frame_trc,
                trc,
                frame_full_range: b[0],
                full_range: b[1],
                gpu_conversion: b[2],
                fail_texrender: b[3],
            },
        )
}

#[test]
fn matches_c_on_random_rebuilds() {
    let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig {
        cases: obs_c_oracle::parity::cases(512),
        failure_persistence: None,
        ..ProptestConfig::default()
    });
    runner
        .run(&any_spec(), |s| {
            let (c, r, same) = compare(&s, Side::Rust);
            prop_assert_eq!(c, r);
            prop_assert!(same);
            Ok(())
        })
        .unwrap();
}
