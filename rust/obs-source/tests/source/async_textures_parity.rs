//! Tier 3: the original C `update_async_textures()` and
//! `update_async_texture()` (`source_async_textures.c`, the extracted file
//! compiled renamed, with `update_async_texrender()`, `upload_raw_frame()`,
//! `select_conversion_technique()`, `need_linear_output()` and
//! `set_eparam()`, and the oracle's original upload decisions and
//! conversion plan) against the Rust exports, each side on its own
//! real-layout source, frame, effect, technique, params, textures,
//! texrenders and plane buffers set up the same way. Both go through the
//! oracle's stand-ins for the image upload, the debug marker, the texrender
//! reset, begin and end, the lookups, the framebuffer sRGB flag, blending,
//! the technique and pass calls, the sets, the SDR white level, the HDR
//! peak level and the draw (the Rust side through the production adapters),
//! over a stand-in core holding the conversion effect and
//! `hdr_nominal_peak_level`, so one log holds every call in order with its
//! arguments (floats as bits, names hashed) and the technique, pass,
//! texrender, marker, blending and framebuffer state; with the clobber bits
//! the stand-ins also grow `async_width` and `async_height`, change the
//! frame's format, transfer, range, `max_luminance`, colour matrix, flip
//! and flags, flip `async_gpu_conversion`, repoint the source's textures 1
//! to 3 and raise the peak level mid-call, so a value read out of place
//! shows. The return, the log, the fields, the frame, the graphics state
//! left and every other byte of the source and frame must match over a grid
//! of formats, ranges, transfers, GPU conversions, texrenders, texture
//! sets, begins, the single-texture wrapper, missing effect, technique and
//! params, and clobbers, and a proptest. Fourteen mutants, built on the
//! same adapters and the same safe core, must not match. No intentional
//! differences or exclusions.
use core::cell::Cell;
use core::ffi::{CStr, c_char, c_void};
use core::ptr::NonNull;
use obs_source::async_textures::{self, Host, MAX_AV_PLANES, Param};
use obs_source::async_upload::{video_format, video_trc};
use obs_source::ffi::source_async_textures as rust;
use proptest::prelude::*;

const EVENTS: usize = 160;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct Spec {
    matrix: [f32; 16],
    range_min: [f32; 3],
    range_max: [f32; 3],
    peak: f32,
    white: f32,
    format: i32,
    format2: i32,
    width: u32,
    height: u32,
    linesize: [u32; MAX_AV_PLANES],
    tex: [i32; MAX_AV_PLANES],
    texrender: i32,
    clobber: u32,
    missing: u32,
    max_luminance: u16,
    trc: u8,
    flags: u8,
    full_range: bool,
    flip: bool,
    gpu_conversion: bool,
    begins: bool,
    fb_srgb: bool,
    single: bool,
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
    width: u32,
    height: u32,
    format: i32,
    state: i32,
    /// `float`, compared as bits
    peak: u32,
    max_luminance: u16,
    trc: u8,
    flags: u8,
    async_flip: bool,
    linear_alpha: bool,
    gpu_conversion: bool,
    fb_srgb: bool,
    frame_flip: bool,
    full_range: bool,
}

unsafe extern "C" {
    fn oracle_atex_new(spec: *const Spec, side: i32) -> *mut c_void;
    fn oracle_atex_free(side: i32);
    fn oracle_atex_watch(side: i32);
    fn oracle_atex_log(out: *mut Log);
    fn oracle_atex_frame(side: i32) -> *const c_void;
    fn oracle_atex_textures(side: i32) -> *mut *mut c_void;
    fn oracle_atex_texrender(side: i32) -> *mut c_void;
    fn oracle_atex_result(side: i32, out: *mut Outcome);
    fn oracle_atex_same() -> bool;
    fn oracle_atex_events() -> usize;
    fn oracle_atex_run() -> bool;

    fn obs_source_async_textures_frame_flip(frame: *const c_void) -> bool;
    fn obs_source_async_textures_frame_flags(frame: *const c_void) -> u8;
    fn obs_source_async_textures_frame_format(frame: *const c_void) -> i32;
    fn obs_source_async_textures_frame_full_range(frame: *const c_void) -> bool;
    fn obs_source_async_textures_frame_trc(frame: *const c_void) -> u8;
    fn obs_source_async_textures_frame_max_luminance(frame: *const c_void) -> u16;
    fn obs_source_async_textures_frame_color_row(frame: *const c_void, row: usize, out: *mut f32);
    fn obs_source_async_textures_set_flip(source: *mut c_void, flip: bool);
    fn obs_source_async_textures_set_linear_alpha(source: *mut c_void, linear_alpha: bool);
    fn obs_source_async_textures_gpu_conversion(source: *const c_void) -> bool;
    fn obs_source_async_textures_width(source: *const c_void) -> u32;
    fn obs_source_async_textures_height(source: *const c_void) -> u32;
    fn obs_source_async_textures_set_image(tex: *mut c_void, frame: *const c_void, plane: usize);
    fn obs_source_async_textures_marker_begin();
    fn obs_source_async_textures_marker_end();
    fn obs_source_async_textures_texrender_reset(texrender: *mut c_void);
    fn obs_source_async_textures_conversion_effect() -> *mut c_void;
    fn obs_source_async_textures_technique(effect: *mut c_void, name: *const c_char)
    -> *mut c_void;
    fn obs_source_async_textures_texrender_begin(texrender: *mut c_void, cx: u32, cy: u32) -> bool;
    fn obs_source_async_textures_framebuffer_srgb() -> bool;
    fn obs_source_async_textures_enable_framebuffer_srgb(enable: bool);
    fn obs_source_async_textures_enable_blending(enable: bool);
    fn obs_source_async_textures_technique_begin(tech: *mut c_void);
    fn obs_source_async_textures_begin_pass(tech: *mut c_void, pass: usize);
    fn obs_source_async_textures_param(effect: *mut c_void, name: *const c_char) -> *mut c_void;
    fn obs_source_async_textures_set_texture(param: *mut c_void, tex: *mut c_void);
    fn obs_source_async_textures_set_float(param: *mut c_void, value: f32);
    fn obs_source_async_textures_hdr_peak_field() -> f32;
    fn obs_source_async_textures_sdr_white_level() -> f32;
    fn obs_source_async_textures_hlg_exponent(hlg_peak_level: f32) -> f32;
    fn obs_source_async_textures_hdr_peak_level() -> f32;
    fn obs_source_async_textures_set_vec4(param: *mut c_void, value: *const f32);
    fn obs_source_async_textures_set_range_min(param: *mut c_void, frame: *const c_void);
    fn obs_source_async_textures_set_range_max(param: *mut c_void, frame: *const c_void);
    fn obs_source_async_textures_draw(mode: i32, start: u32, count: u32);
    fn obs_source_async_textures_end_pass(tech: *mut c_void);
    fn obs_source_async_textures_technique_end(tech: *mut c_void);
    fn obs_source_async_textures_texrender_end(texrender: *mut c_void);
}

/// The export's core on the adapters, with one change each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mutant {
    /// `async_flip` is always false.
    FlipIgnored,
    /// `async_linear_alpha` is always false.
    LinearAlphaIgnored,
    /// `async_gpu_conversion` is never looked at (always false).
    GpuConversionIgnored,
    /// The texrender is not reset.
    NoReset,
    /// The size is read before the upload.
    SizeBeforeUpload,
    /// The frame's format is read once and kept.
    FormatCached,
    /// Blending is not switched back on.
    BlendingNotRestored,
    /// The framebuffer sRGB flag is not restored.
    FbNotRestored,
    /// The range is never set.
    RangeNeverSet,
    /// Plane 7 is never uploaded.
    Plane7Skipped,
    /// The HLG exponent takes the unclamped peak level.
    HlgPeakUnclamped,
    /// No debug marker.
    NoMarker,
    /// Each texture is read once and kept.
    TexturesCached,
    /// The colour matrix is read before the texrender begins.
    MatrixEarly,
}

const MUTANTS: [Mutant; 14] = [
    Mutant::FlipIgnored,
    Mutant::LinearAlphaIgnored,
    Mutant::GpuConversionIgnored,
    Mutant::NoReset,
    Mutant::SizeBeforeUpload,
    Mutant::FormatCached,
    Mutant::BlendingNotRestored,
    Mutant::FbNotRestored,
    Mutant::RangeNeverSet,
    Mutant::Plane7Skipped,
    Mutant::HlgPeakUnclamped,
    Mutant::NoMarker,
    Mutant::TexturesCached,
    Mutant::MatrixEarly,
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
struct Arr(*const *mut c_void);

#[derive(Clone, Copy)]
struct Ptr(*mut c_void);

#[derive(Clone, Copy)]
struct Tex(NonNull<c_void>);

struct MutantHost {
    mutant: Mutant,
    size: Cell<Option<(u32, u32)>>,
    format: Cell<Option<i32>>,
    peak: Cell<f32>,
    set_fb: Cell<u32>,
    textures: Cell<[Option<Option<Tex>>; MAX_AV_PLANES]>,
    matrix: Cell<Option<[[f32; 4]; 3]>>,
}

impl MutantHost {
    fn new(mutant: Mutant) -> Self {
        MutantHost {
            mutant,
            size: Cell::new(None),
            format: Cell::new(None),
            peak: Cell::new(0.0),
            set_fb: Cell::new(0),
            textures: Cell::new([None; MAX_AV_PLANES]),
            matrix: Cell::new(None),
        }
    }
    fn is(&self, m: Mutant) -> bool {
        self.mutant == m
    }
    fn row(frame: Fr, row: usize) -> [f32; 4] {
        let mut out = [0.0_f32; 4];
        unsafe { obs_source_async_textures_frame_color_row(frame.0, row, out.as_mut_ptr()) };
        out
    }
}

// SAFETY (every call): the oracle's live source, frame and texture array
// and the pointers its stand-ins gave, called as the core calls the
// production host.
impl Host for MutantHost {
    type Source = Src;
    type Frame = Fr;
    type Textures = Arr;
    type Texture = Tex;
    type Texrender = Tex;
    type Effect = Ptr;
    type Technique = Ptr;
    type Param = Ptr;
    fn frame_flip(&self, f: Fr) -> bool {
        unsafe { obs_source_async_textures_frame_flip(f.0) }
    }
    fn frame_flags(&self, f: Fr) -> u8 {
        unsafe { obs_source_async_textures_frame_flags(f.0) }
    }
    fn frame_format(&self, f: Fr) -> i32 {
        if self.is(Mutant::FormatCached)
            && let Some(format) = self.format.get()
        {
            return format;
        }
        let format = unsafe { obs_source_async_textures_frame_format(f.0) };
        self.format.set(Some(format));
        format
    }
    fn frame_full_range(&self, f: Fr) -> bool {
        unsafe { obs_source_async_textures_frame_full_range(f.0) }
    }
    fn frame_trc(&self, f: Fr) -> u8 {
        unsafe { obs_source_async_textures_frame_trc(f.0) }
    }
    fn frame_max_luminance(&self, f: Fr) -> u16 {
        unsafe { obs_source_async_textures_frame_max_luminance(f.0) }
    }
    fn frame_color_row(&self, f: Fr, row: usize) -> [f32; 4] {
        if self.is(Mutant::MatrixEarly)
            && let Some(rows) = self.matrix.get()
        {
            return rows[row];
        }
        Self::row(f, row)
    }
    fn set_async_flip(&self, s: Src, flip: bool) {
        let flip = flip && !self.is(Mutant::FlipIgnored);
        unsafe { obs_source_async_textures_set_flip(s.0, flip) }
    }
    fn set_async_linear_alpha(&self, s: Src, linear_alpha: bool) {
        let linear_alpha = linear_alpha && !self.is(Mutant::LinearAlphaIgnored);
        unsafe { obs_source_async_textures_set_linear_alpha(s.0, linear_alpha) }
    }
    fn async_gpu_conversion(&self, s: Src) -> bool {
        if self.is(Mutant::GpuConversionIgnored) {
            return false;
        }
        unsafe { obs_source_async_textures_gpu_conversion(s.0) }
    }
    fn async_width(&self, s: Src) -> u32 {
        if let Some((w, _)) = self.size.get() {
            return w;
        }
        unsafe { obs_source_async_textures_width(s.0) }
    }
    fn async_height(&self, s: Src) -> u32 {
        if let Some((_, h)) = self.size.get() {
            return h;
        }
        unsafe { obs_source_async_textures_height(s.0) }
    }
    fn texture(&self, textures: Arr, plane: usize) -> Option<Tex> {
        if self.is(Mutant::Plane7Skipped) && plane == 7 {
            return None;
        }
        let mut cache = self.textures.get();
        if self.is(Mutant::TexturesCached)
            && let Some(tex) = cache[plane]
        {
            return tex;
        }
        let tex = NonNull::new(unsafe { *textures.0.add(plane) }).map(Tex);
        cache[plane] = Some(tex);
        self.textures.set(cache);
        tex
    }
    fn set_image(&self, tex: Option<Tex>, f: Fr, plane: usize) {
        let tex = tex.map_or(core::ptr::null_mut(), |t| t.0.as_ptr());
        unsafe { obs_source_async_textures_set_image(tex, f.0, plane) }
    }
    fn marker_begin(&self) {
        if !self.is(Mutant::NoMarker) {
            unsafe { obs_source_async_textures_marker_begin() }
        }
    }
    fn marker_end(&self) {
        if !self.is(Mutant::NoMarker) {
            unsafe { obs_source_async_textures_marker_end() }
        }
    }
    fn texrender_reset(&self, texrender: Tex) {
        if !self.is(Mutant::NoReset) {
            unsafe { obs_source_async_textures_texrender_reset(texrender.0.as_ptr()) }
        }
    }
    fn conversion_effect(&self) -> Ptr {
        Ptr(unsafe { obs_source_async_textures_conversion_effect() })
    }
    fn technique(&self, effect: Ptr, name: Option<&'static CStr>) -> Ptr {
        let name = name.map_or(core::ptr::null(), CStr::as_ptr);
        Ptr(unsafe { obs_source_async_textures_technique(effect.0, name) })
    }
    fn texrender_begin(&self, texrender: Tex, cx: u32, cy: u32) -> bool {
        unsafe { obs_source_async_textures_texrender_begin(texrender.0.as_ptr(), cx, cy) }
    }
    fn framebuffer_srgb_enabled(&self) -> bool {
        unsafe { obs_source_async_textures_framebuffer_srgb() }
    }
    fn enable_framebuffer_srgb(&self, enable: bool) {
        let n = self.set_fb.get();
        self.set_fb.set(n + 1);
        if !(self.is(Mutant::FbNotRestored) && n == 1) {
            unsafe { obs_source_async_textures_enable_framebuffer_srgb(enable) }
        }
    }
    fn enable_blending(&self, enable: bool) {
        if !(self.is(Mutant::BlendingNotRestored) && enable) {
            unsafe { obs_source_async_textures_enable_blending(enable) }
        }
    }
    fn technique_begin(&self, tech: Ptr) {
        unsafe { obs_source_async_textures_technique_begin(tech.0) }
    }
    fn technique_begin_pass(&self, tech: Ptr, pass: usize) {
        unsafe { obs_source_async_textures_begin_pass(tech.0, pass) }
    }
    fn param(&self, effect: Ptr, param: Param) -> Ptr {
        let name: &CStr = param.name();
        Ptr(unsafe { obs_source_async_textures_param(effect.0, name.as_ptr()) })
    }
    fn set_texture(&self, param: Ptr, tex: Tex) {
        unsafe { obs_source_async_textures_set_texture(param.0, tex.0.as_ptr()) }
    }
    fn set_float(&self, param: Ptr, value: f32) {
        unsafe { obs_source_async_textures_set_float(param.0, value) }
    }
    fn hdr_nominal_peak_level_field(&self) -> f32 {
        let peak = unsafe { obs_source_async_textures_hdr_peak_field() };
        self.peak.set(peak);
        peak
    }
    fn sdr_white_level(&self) -> f32 {
        unsafe { obs_source_async_textures_sdr_white_level() }
    }
    fn hlg_exponent(&self, hlg_peak_level: f32) -> f32 {
        let level = if self.is(Mutant::HlgPeakUnclamped) {
            self.peak.get()
        } else {
            hlg_peak_level
        };
        unsafe { obs_source_async_textures_hlg_exponent(level) }
    }
    fn hdr_nominal_peak_level(&self) -> f32 {
        unsafe { obs_source_async_textures_hdr_peak_level() }
    }
    fn set_vec4(&self, param: Ptr, value: [f32; 4]) {
        unsafe { obs_source_async_textures_set_vec4(param.0, value.as_ptr()) }
    }
    fn set_range_min(&self, param: Ptr, f: Fr) {
        if !self.is(Mutant::RangeNeverSet) {
            unsafe { obs_source_async_textures_set_range_min(param.0, f.0) }
        }
    }
    fn set_range_max(&self, param: Ptr, f: Fr) {
        if !self.is(Mutant::RangeNeverSet) {
            unsafe { obs_source_async_textures_set_range_max(param.0, f.0) }
        }
    }
    fn draw(&self, mode: i32, start: u32, count: u32) {
        unsafe { obs_source_async_textures_draw(mode, start, count) }
    }
    fn technique_end_pass(&self, tech: Ptr) {
        unsafe { obs_source_async_textures_end_pass(tech.0) }
    }
    fn technique_end(&self, tech: Ptr) {
        unsafe { obs_source_async_textures_technique_end(tech.0) }
    }
    fn texrender_end(&self, texrender: Tex) {
        unsafe { obs_source_async_textures_texrender_end(texrender.0.as_ptr()) }
    }
}

/// The mutants that read early do it here: at the reset (the size) and at
/// the begin (the matrix), through a wrapper of the core's steps.
struct EarlyHost<'a>(&'a MutantHost, Src, Fr);

impl Host for EarlyHost<'_> {
    type Source = Src;
    type Frame = Fr;
    type Textures = Arr;
    type Texture = Tex;
    type Texrender = Tex;
    type Effect = Ptr;
    type Technique = Ptr;
    type Param = Ptr;
    fn frame_flip(&self, f: Fr) -> bool {
        self.0.frame_flip(f)
    }
    fn frame_flags(&self, f: Fr) -> u8 {
        self.0.frame_flags(f)
    }
    fn frame_format(&self, f: Fr) -> i32 {
        self.0.frame_format(f)
    }
    fn frame_full_range(&self, f: Fr) -> bool {
        self.0.frame_full_range(f)
    }
    fn frame_trc(&self, f: Fr) -> u8 {
        self.0.frame_trc(f)
    }
    fn frame_max_luminance(&self, f: Fr) -> u16 {
        self.0.frame_max_luminance(f)
    }
    fn frame_color_row(&self, f: Fr, row: usize) -> [f32; 4] {
        self.0.frame_color_row(f, row)
    }
    fn set_async_flip(&self, s: Src, flip: bool) {
        self.0.set_async_flip(s, flip)
    }
    fn set_async_linear_alpha(&self, s: Src, linear_alpha: bool) {
        self.0.set_async_linear_alpha(s, linear_alpha)
    }
    fn async_gpu_conversion(&self, s: Src) -> bool {
        self.0.async_gpu_conversion(s)
    }
    fn async_width(&self, s: Src) -> u32 {
        self.0.async_width(s)
    }
    fn async_height(&self, s: Src) -> u32 {
        self.0.async_height(s)
    }
    fn texture(&self, textures: Arr, plane: usize) -> Option<Tex> {
        self.0.texture(textures, plane)
    }
    fn set_image(&self, tex: Option<Tex>, f: Fr, plane: usize) {
        self.0.set_image(tex, f, plane)
    }
    fn marker_begin(&self) {
        self.0.marker_begin()
    }
    fn marker_end(&self) {
        self.0.marker_end()
    }
    fn texrender_reset(&self, texrender: Tex) {
        if self.0.is(Mutant::SizeBeforeUpload) {
            let s = self.1;
            self.0.size.set(Some(unsafe {
                (
                    obs_source_async_textures_width(s.0),
                    obs_source_async_textures_height(s.0),
                )
            }));
        }
        self.0.texrender_reset(texrender)
    }
    fn conversion_effect(&self) -> Ptr {
        self.0.conversion_effect()
    }
    fn technique(&self, effect: Ptr, name: Option<&'static CStr>) -> Ptr {
        self.0.technique(effect, name)
    }
    fn texrender_begin(&self, texrender: Tex, cx: u32, cy: u32) -> bool {
        if self.0.is(Mutant::MatrixEarly) {
            let f = self.2;
            self.0.matrix.set(Some([
                MutantHost::row(f, 0),
                MutantHost::row(f, 1),
                MutantHost::row(f, 2),
            ]));
        }
        self.0.texrender_begin(texrender, cx, cy)
    }
    fn framebuffer_srgb_enabled(&self) -> bool {
        self.0.framebuffer_srgb_enabled()
    }
    fn enable_framebuffer_srgb(&self, enable: bool) {
        self.0.enable_framebuffer_srgb(enable)
    }
    fn enable_blending(&self, enable: bool) {
        self.0.enable_blending(enable)
    }
    fn technique_begin(&self, tech: Ptr) {
        self.0.technique_begin(tech)
    }
    fn technique_begin_pass(&self, tech: Ptr, pass: usize) {
        self.0.technique_begin_pass(tech, pass)
    }
    fn param(&self, effect: Ptr, param: Param) -> Ptr {
        self.0.param(effect, param)
    }
    fn set_texture(&self, param: Ptr, tex: Tex) {
        self.0.set_texture(param, tex)
    }
    fn set_float(&self, param: Ptr, value: f32) {
        self.0.set_float(param, value)
    }
    fn hdr_nominal_peak_level_field(&self) -> f32 {
        self.0.hdr_nominal_peak_level_field()
    }
    fn sdr_white_level(&self) -> f32 {
        self.0.sdr_white_level()
    }
    fn hlg_exponent(&self, hlg_peak_level: f32) -> f32 {
        self.0.hlg_exponent(hlg_peak_level)
    }
    fn hdr_nominal_peak_level(&self) -> f32 {
        self.0.hdr_nominal_peak_level()
    }
    fn set_vec4(&self, param: Ptr, value: [f32; 4]) {
        self.0.set_vec4(param, value)
    }
    fn set_range_min(&self, param: Ptr, f: Fr) {
        self.0.set_range_min(param, f)
    }
    fn set_range_max(&self, param: Ptr, f: Fr) {
        self.0.set_range_max(param, f)
    }
    fn draw(&self, mode: i32, start: u32, count: u32) {
        self.0.draw(mode, start, count)
    }
    fn technique_end_pass(&self, tech: Ptr) {
        self.0.technique_end_pass(tech)
    }
    fn technique_end(&self, tech: Ptr) {
        self.0.technique_end(tech)
    }
    fn texrender_end(&self, texrender: Tex) {
        self.0.texrender_end(texrender)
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
    unsafe { oracle_atex_log(&mut *log) };
    let n = usize::try_from(log.events).unwrap().min(EVENTS);
    log.event[..n].to_vec()
}

fn outcome(side: i32) -> Outcome {
    let mut out = Outcome {
        tex: [0; MAX_AV_PLANES],
        width: 0,
        height: 0,
        format: 0,
        state: 0,
        peak: 0,
        max_luminance: 0,
        trc: 0,
        flags: 0,
        async_flip: false,
        linear_alpha: false,
        gpu_conversion: false,
        fb_srgb: false,
        frame_flip: false,
        full_range: false,
    };
    unsafe { oracle_atex_result(side, &mut out) };
    out
}

/// One upload by `side` on its own source (side 0 for the C, 1 for the
/// others), the source left for [`compare`].
fn upload(spec: &Spec, side: Side) -> Run {
    let k = i32::from(!matches!(side, Side::C));
    let source = unsafe { oracle_atex_new(spec, k) };
    unsafe { oracle_atex_watch(k) };
    let frame = unsafe { oracle_atex_frame(k) };
    let textures = unsafe { oracle_atex_textures(k) };
    let texrender = unsafe { oracle_atex_texrender(k) };
    let result = match side {
        Side::C => unsafe { oracle_atex_run() },
        Side::Rust if spec.single => unsafe {
            rust::update_async_texture(source, frame, *textures, texrender)
        },
        Side::Rust => unsafe { rust::update_async_textures(source, frame, textures, texrender) },
        Side::Mutant(mutant) => {
            let host = MutantHost::new(mutant);
            let early = EarlyHost(&host, Src(source), Fr(frame));
            let single;
            let array = if spec.single {
                let mut one = [core::ptr::null_mut(); MAX_AV_PLANES];
                one[0] = unsafe { *textures };
                single = one;
                single.as_ptr()
            } else {
                textures.cast_const()
            };
            async_textures::update_async_textures(
                &early,
                Src(source),
                Fr(frame),
                Arr(array),
                NonNull::new(texrender).map(Tex),
            )
        }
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
    let c = upload(spec, Side::C);
    let other = upload(spec, side);
    let same = unsafe { oracle_atex_same() };
    unsafe {
        oracle_atex_free(0);
        oracle_atex_free(1);
    }
    (c, other, same)
}

fn matches(spec: &Spec, side: Side) -> bool {
    let (c, other, same) = compare(spec, side);
    c == other && same
}

// ---------------------------------------------------------------- cases

/// The planes of each format the grid uses.
fn planes(format: i32) -> usize {
    match format {
        video_format::NV12 => 2,
        video_format::I420 | video_format::I010 => 3,
        _ => 1,
    }
}

/// A limited range BT.709-like matrix, 0.25 apart from 1.
fn matrix() -> [f32; 16] {
    core::array::from_fn(|i| 1.0 + 0.25 * f32::from(u8::try_from(i).unwrap()))
}

/// A full-range NV12 frame of 1920 x 1080 for a source converting on the
/// GPU into texrender 0, an SDR transfer.
fn spec() -> Spec {
    let mut tex = [-1; MAX_AV_PLANES];
    tex[0] = 0;
    tex[1] = 1;
    Spec {
        matrix: matrix(),
        range_min: [16.0 / 255.0, 0.0625, 0.0625],
        range_max: [235.0 / 255.0, 0.9375, 0.9375],
        peak: 1000.0,
        white: 300.0,
        format: video_format::NV12,
        format2: video_format::I010,
        width: 1920,
        height: 1080,
        linesize: [1920, 1920, 0, 0, 0, 0, 0, 0],
        tex,
        texrender: 0,
        clobber: 0,
        missing: 0,
        max_luminance: 0,
        trc: video_trc::SRGB,
        flags: 0,
        full_range: true,
        flip: false,
        gpu_conversion: true,
        begins: true,
        fb_srgb: false,
        single: false,
    }
}

const CLOBBERS: [u32; 10] = [0, 1, 2, 4, 8, 16, 32, 64, 128, 255];

const FORMATS: [i32; 6] = [
    video_format::BGRA,
    video_format::NV12,
    video_format::I420,
    video_format::I010,
    video_format::Y800,
    video_format::P216,
];

/// Visits every case of the grid with its index, built one at a time;
/// `visit` returns false to stop.
fn for_each_case(mut visit: impl FnMut(u64, &Spec) -> bool) {
    let mut index = 0_u64;
    for format in FORMATS {
        for full_range in [true, false] {
            for gpu_conversion in [false, true] {
                for texrender in [-1, 0] {
                    for textures in 0..3 {
                        for extra in 0..4_u32 {
                            for missing in [0, 7] {
                                for clobber in CLOBBERS {
                                    let mut s = spec();
                                    s.format = format;
                                    s.format2 = if format == video_format::I010 {
                                        video_format::NV12
                                    } else {
                                        video_format::I010
                                    };
                                    s.full_range = full_range;
                                    s.gpu_conversion = gpu_conversion;
                                    s.texrender = texrender;
                                    s.tex = core::array::from_fn(|c| match textures {
                                        // the format's planes
                                        0 if c < planes(format) => i32::try_from(c).unwrap(),
                                        // the first NULL, the rest the format's
                                        1 if c > 0 && c < planes(format) => {
                                            i32::try_from(c).unwrap()
                                        }
                                        // all eight
                                        2 => i32::try_from(c).unwrap(),
                                        _ => -1,
                                    });
                                    s.begins = extra != 1;
                                    s.single = extra == 2;
                                    s.missing = missing;
                                    s.clobber = clobber;
                                    // cheap variety from the index
                                    s.trc = u8::try_from(index % 4).unwrap();
                                    s.flags = [0, 1, 0xff][usize::try_from(index % 3).unwrap()];
                                    s.flip = index % 5 < 2;
                                    s.fb_srgb = index % 7 < 3;
                                    s.peak = [500.0, 1000.0, 2000.0]
                                        [usize::try_from(index % 3).unwrap()];
                                    s.max_luminance = u16::try_from(index % 1000).unwrap();
                                    if extra == 3 {
                                        s.width = 0;
                                        s.height = 7;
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
    assert_eq!(unsafe { oracle_atex_events() }, EVENTS);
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

fn bits(value: f32) -> i64 {
    i64::from(value.to_bits())
}

/// The oracle's FNV-1a of a name, shifted right by one.
fn fnv(name: &CStr) -> i64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in name.to_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    i64::try_from(h >> 1).unwrap()
}

/// The log of a limited range NV12 frame through the texrender: every call,
/// its arguments and the state it ran in, in the C's order.
#[test]
fn the_logs_see_every_call_in_order() {
    let mut s = spec();
    s.full_range = false;
    s.width = 4;
    s.height = 2;
    s.fb_srgb = true;
    s.max_luminance = 400;
    let (c, r, same) = compare(&s, Side::Rust);
    assert_eq!(c, r);
    assert!(same);
    assert!(c.result);
    let kinds: Vec<u32> = c.log.iter().map(|e| e.kind).collect();
    // marker, reset, two uploads, the technique, the begin, the flag,
    // blending, technique and pass, two images, six sizes, the white level,
    // four HDR params (the peak getter before hdr_lmax), three vectors, the
    // range, the draw and the ends
    assert_eq!(
        kinds,
        [
            2, 4, 1, 1, 5, 6, 7, 8, 9, 10, 11, 12, 13, 12, 13, 12, 14, 12, 14, 12, 14, 12, 14, 12,
            14, 12, 14, 15, 12, 14, 12, 14, 12, 14, 16, 12, 14, 12, 17, 12, 17, 12, 17, 12, 18, 12,
            18, 19, 20, 21, 9, 8, 22, 3
        ]
    );
    let e = &c.log;
    // the marker: "Convert Format"
    assert_eq!(e[0].a, fnv(c"Convert Format"));
    // planes 0 and 1 from their buffers, not flipped
    assert_eq!((e[2].a, e[2].b, e[2].c, e[2].d), (0, 0, 1920, 0));
    assert_eq!((e[3].a, e[3].b, e[3].c, e[3].d), (1, 1, 1920, 0));
    // the begin at 4 x 2, then linear off inside the texrender and the
    // marker (the flag was on)
    assert_eq!((e[5].a, e[5].b, e[5].c), (0, 4, 2));
    assert_eq!((e[7].kind, e[7].a, e[7].state), (8, 0, 4 | 8 | 32));
    // the sizes, as bits
    assert_eq!((e[16].a, e[16].b), (4, bits(4.0)));
    assert_eq!((e[26].a, e[26].b), (9, bits(0.5 / 2.0)));
    // hdr_lw is the frame's max_luminance
    assert_eq!((e[33].a, e[33].b), (12, bits(400.0)));
    // the range, both from the frame, three floats
    let range = &e[44];
    assert_eq!((range.kind, range.a, range.b, range.c), (18, 17, 0, 12));
    assert_eq!(e[46].b, 1);
    // the draw: GS_TRIS, 0, 3, in the pass, in the texrender, blending off
    assert_eq!((e[47].kind, e[47].a, e[47].b, e[47].c), (19, 3, 0, 3));
    assert_eq!(e[47].state & 0x17, 0x17);
    assert_eq!(c.outcome.state, 0);
    assert!(c.outcome.fb_srgb);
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
            any::<[u32; 16]>(),
            any::<[u32; 6]>(),
            any::<(u32, u32)>(),
            -1..27_i32,
            -1..27_i32,
            any::<(u32, u32)>(),
        ),
        (
            proptest::array::uniform8(0..4096_u32),
            proptest::array::uniform8(any_token(8)),
            any_token(2),
            any::<u8>(),
            0..8_u32,
            any::<u16>(),
        ),
        (any::<u8>(), any::<u8>(), any::<[bool; 6]>()),
    )
        .prop_map(
            |(
                (matrix, range, (peak, white), format, format2, (width, height)),
                (linesize, tex, texrender, clobber, missing, max_luminance),
                (trc, flags, b),
            )| {
                Spec {
                    matrix: matrix.map(f32::from_bits),
                    range_min: [range[0], range[1], range[2]].map(f32::from_bits),
                    range_max: [range[3], range[4], range[5]].map(f32::from_bits),
                    peak: f32::from_bits(peak),
                    white: f32::from_bits(white),
                    format,
                    format2,
                    width,
                    height,
                    linesize,
                    tex,
                    texrender,
                    clobber: u32::from(clobber),
                    missing,
                    max_luminance,
                    trc,
                    flags,
                    full_range: b[0],
                    flip: b[1],
                    gpu_conversion: b[2],
                    begins: b[3],
                    fb_srgb: b[4],
                    single: b[5],
                }
            },
        )
}

#[test]
fn matches_c_on_random_uploads() {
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
