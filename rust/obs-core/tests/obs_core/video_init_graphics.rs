//! Tier 1: the safe core of `libobs/obs-video-init-graphics.c.h` (#7183).
//!
//! A recording `Host` poses as the core's video state, the caller's
//! `obs_video_info` and the graphics calls: it logs every step in order with
//! its arguments and the answer each method gave, and stores what the core
//! writes so a later failure can be checked not to roll anything back. That
//! pins the C's order: the outer profile around `gs_create`, the error mapping
//! that stops before anything else, the memory hook and both levels, the
//! shader profile and entered context, the eleven effect files in order (the
//! default-rectangle one gated by the first device-type query), the point
//! sampler and 2x2 RGBA transparent texture, the independent second OpenGL
//! query and the exact required-resource reads, then the unconditional
//! context leave and both profile ends.

use core::ffi::CStr;

use obs_core::video_init_graphics::{
    Effect, GS_DEVICE_OPENGL, GS_ERROR_MODULE_NOT_FOUND, GS_ERROR_NOT_SUPPORTED, GS_SUCCESS, Host,
    OBS_VIDEO_FAIL, OBS_VIDEO_MODULE_NOT_FOUND, OBS_VIDEO_NOT_SUPPORTED, OBS_VIDEO_SUCCESS,
    PointSampler, init_graphics,
};
use obs_core::video_plan::GsColorFormat;

/// The caller's `struct obs_video_info`.
const OVI: usize = 0x200;
/// The graphics pointer the fake's successful `create_graphics` stores.
const GRAPHICS: usize = 0x100;
/// The sampler handle the fake hands out.
const SAMPLER: usize = 0x300;
/// The texture handle the fake hands out.
const TEXTURE: usize = 0x400;

const PROFILE_INIT: &CStr = c"obs_init_graphics";
const PROFILE_SHADER: &CStr = c"shader compilation";

const DEFAULT_FILE: &CStr = c"default.effect";
const DEFAULT_RECT_FILE: &CStr = c"default_rect.effect";
const OPAQUE_FILE: &CStr = c"opaque.effect";
const SOLID_FILE: &CStr = c"solid.effect";
const REPEAT_FILE: &CStr = c"repeat.effect";
const CONVERSION_FILE: &CStr = c"format_conversion.effect";
const BICUBIC_FILE: &CStr = c"bicubic_scale.effect";
const LANCZOS_FILE: &CStr = c"lanczos_scale.effect";
const AREA_FILE: &CStr = c"area.effect";
const BILINEAR_LOWRES_FILE: &CStr = c"bilinear_lowres_scale.effect";
const PREMULTIPLIED_ALPHA_FILE: &CStr = c"premultiplied_alpha.effect";

/// The effect files in the original's load order; the index is the handle's
/// value minus one.
const EFFECT_FILES: [&CStr; 11] = [
    DEFAULT_FILE,
    DEFAULT_RECT_FILE,
    OPAQUE_FILE,
    SOLID_FILE,
    REPEAT_FILE,
    CONVERSION_FILE,
    BICUBIC_FILE,
    LANCZOS_FILE,
    AREA_FILE,
    BILINEAR_LOWRES_FILE,
    PREMULTIPLIED_ALPHA_FILE,
];

/// The point sampler the original builds: `{0}` with only `max_anisotropy`
/// set to 1.
const POINT_SAMPLER_VALUE: PointSampler = PointSampler {
    filter: 0,
    address_u: 0,
    address_v: 0,
    address_w: 0,
    max_anisotropy: 1,
    border_color: 0,
};

/// The five effects loaded but not checked by the predicate.
const UNCHECKED: [(Effect, &CStr); 5] = [
    (Effect::Repeat, REPEAT_FILE),
    (Effect::Bicubic, BICUBIC_FILE),
    (Effect::Lanczos, LANCZOS_FILE),
    (Effect::Area, AREA_FILE),
    (Effect::BilinearLowres, BILINEAR_LOWRES_FILE),
];

/// The six required effect slots the success predicate reads, in read order.
const CHECKED_EFFECTS: [Effect; 6] = [
    Effect::Default,
    Effect::DefaultRect,
    Effect::Opaque,
    Effect::Solid,
    Effect::Conversion,
    Effect::PremultipliedAlpha,
];

/// All eleven effect slots, in the original load order.
const ALL_EFFECTS: [Effect; 11] = [
    Effect::Default,
    Effect::DefaultRect,
    Effect::Opaque,
    Effect::Solid,
    Effect::Repeat,
    Effect::Conversion,
    Effect::Bicubic,
    Effect::Lanczos,
    Effect::Area,
    Effect::BilinearLowres,
    Effect::PremultipliedAlpha,
];

/// One call the core made, in order, with what it got back.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    ProfileStart(&'static CStr),
    CreateGraphics(usize, i32),
    ProfileEnd(&'static CStr),
    StoreMemoryHook,
    StoreSdrWhiteLevel(u32),
    StoreHdrNominalPeakLevel(u32),
    EnterContext(Option<usize>),
    FindDataFile(&'static CStr, &'static CStr),
    CreateEffectFromFile(&'static CStr, Option<usize>),
    StoreEffect(Effect, Option<usize>),
    FreeFile(&'static CStr),
    DeviceType(i32),
    CreatePointSampler(PointSampler, Option<usize>),
    StorePointSampler(Option<usize>),
    CreateTransparentTexture {
        width: u32,
        height: u32,
        format: GsColorFormat,
        levels: u32,
        data: [u8; 16],
        flags: u32,
        returned: Option<usize>,
    },
    StoreTransparentTexture(Option<usize>),
    ReadEffect(Effect, Option<usize>),
    ReadPointSampler(Option<usize>),
    ReadTransparentTexture(Option<usize>),
    LeaveContext,
}

/// What the host answers each step.
#[derive(Debug, Clone)]
struct Answers {
    create: i32,
    device_types: [i32; 2],
    fail_files: Vec<&'static CStr>,
    sampler_ok: bool,
    texture_ok: bool,
}

impl Default for Answers {
    fn default() -> Self {
        Self {
            create: GS_SUCCESS,
            device_types: [GS_DEVICE_OPENGL, GS_DEVICE_OPENGL],
            fail_files: Vec::new(),
            sampler_ok: true,
            texture_ok: true,
        }
    }
}

#[derive(Debug, Default)]
struct Fake {
    answers: Answers,
    steps: Vec<Step>,
    graphics: Option<usize>,
    memory_hook: bool,
    sdr_white_level: Option<f32>,
    hdr_nominal_peak_level: Option<f32>,
    effects: [Option<usize>; 11],
    point_sampler: Option<usize>,
    transparent_texture: Option<usize>,
    device_calls: usize,
}

impl Fake {
    fn with_create(mut self, code: i32) -> Self {
        self.answers.create = code;
        self
    }

    fn with_devices(mut self, first: i32, second: i32) -> Self {
        self.answers.device_types = [first, second];
        self
    }

    fn failing(mut self, file: &'static CStr) -> Self {
        self.answers.fail_files.push(file);
        self
    }

    fn without_sampler(mut self) -> Self {
        self.answers.sampler_ok = false;
        self
    }

    fn without_texture(mut self) -> Self {
        self.answers.texture_ok = false;
        self
    }

    fn slot(&self, which: Effect) -> Option<usize> {
        self.effects.get(which as usize).copied().flatten()
    }
}

fn effect_handle(filename: &'static CStr) -> Option<usize> {
    EFFECT_FILES
        .iter()
        .position(|&file| file == filename)
        .map(|index| index + 1)
}

impl Host for Fake {
    type Ovi = usize;
    type Name = &'static CStr;
    type Effect = usize;
    type Sampler = usize;
    type Texture = usize;

    fn profile_start(&mut self, name: &'static CStr) {
        self.steps.push(Step::ProfileStart(name));
    }

    fn create_graphics(&mut self, ovi: usize) -> i32 {
        let answer = self.answers.create;
        self.steps.push(Step::CreateGraphics(ovi, answer));
        if answer == GS_SUCCESS {
            self.graphics = Some(GRAPHICS);
        }
        answer
    }

    fn profile_end(&mut self, name: &'static CStr) {
        self.steps.push(Step::ProfileEnd(name));
    }

    fn store_memory_hook(&mut self) {
        self.memory_hook = true;
        self.steps.push(Step::StoreMemoryHook);
    }

    fn store_sdr_white_level(&mut self, level: f32) {
        self.sdr_white_level = Some(level);
        self.steps.push(Step::StoreSdrWhiteLevel(level.to_bits()));
    }

    fn store_hdr_nominal_peak_level(&mut self, level: f32) {
        self.hdr_nominal_peak_level = Some(level);
        self.steps
            .push(Step::StoreHdrNominalPeakLevel(level.to_bits()));
    }

    fn enter_context(&mut self) {
        self.steps.push(Step::EnterContext(self.graphics));
    }

    fn find_data_file(&mut self, file: &'static CStr) -> &'static CStr {
        self.steps.push(Step::FindDataFile(file, file));
        file
    }

    fn create_effect_from_file(&mut self, filename: &'static CStr) -> Option<usize> {
        let answer = if self.answers.fail_files.contains(&filename) {
            None
        } else {
            effect_handle(filename)
        };
        self.steps
            .push(Step::CreateEffectFromFile(filename, answer));
        answer
    }

    fn store_effect(&mut self, which: Effect, effect: Option<usize>) {
        if let Some(slot) = self.effects.get_mut(which as usize) {
            *slot = effect;
        }
        self.steps.push(Step::StoreEffect(which, effect));
    }

    fn free_file(&mut self, filename: &'static CStr) {
        self.steps.push(Step::FreeFile(filename));
    }

    fn device_type(&mut self) -> i32 {
        let answer = self
            .answers
            .device_types
            .get(self.device_calls)
            .copied()
            .unwrap_or(0);
        self.device_calls = self.device_calls.saturating_add(1);
        self.steps.push(Step::DeviceType(answer));
        answer
    }

    fn create_point_sampler(&mut self, info: &PointSampler) -> Option<usize> {
        let answer = self.answers.sampler_ok.then_some(SAMPLER);
        self.steps.push(Step::CreatePointSampler(*info, answer));
        answer
    }

    fn store_point_sampler(&mut self, sampler: Option<usize>) {
        self.point_sampler = sampler;
        self.steps.push(Step::StorePointSampler(sampler));
    }

    fn create_transparent_texture(
        &mut self,
        width: u32,
        height: u32,
        format: GsColorFormat,
        levels: u32,
        data: &[u8; 16],
        flags: u32,
    ) -> Option<usize> {
        let returned = self.answers.texture_ok.then_some(TEXTURE);
        self.steps.push(Step::CreateTransparentTexture {
            width,
            height,
            format,
            levels,
            data: *data,
            flags,
            returned,
        });
        returned
    }

    fn store_transparent_texture(&mut self, texture: Option<usize>) {
        self.transparent_texture = texture;
        self.steps.push(Step::StoreTransparentTexture(texture));
    }

    fn effect(&mut self, which: Effect) -> Option<usize> {
        let value = self.slot(which);
        self.steps.push(Step::ReadEffect(which, value));
        value
    }

    fn point_sampler(&mut self) -> Option<usize> {
        let value = self.point_sampler;
        self.steps.push(Step::ReadPointSampler(value));
        value
    }

    fn transparent_texture(&mut self) -> Option<usize> {
        let value = self.transparent_texture;
        self.steps.push(Step::ReadTransparentTexture(value));
        value
    }

    fn leave_context(&mut self) {
        self.steps.push(Step::LeaveContext);
    }
}

fn expected_reads(
    effects: [Option<usize>; 6],
    transparent_texture: Option<usize>,
    point_sampler: Option<usize>,
) -> Vec<Step> {
    let reads = CHECKED_EFFECTS
        .into_iter()
        .zip(effects)
        .map(|(which, value)| Step::ReadEffect(which, value));
    reads
        .chain([
            Step::ReadTransparentTexture(transparent_texture),
            Step::ReadPointSampler(point_sampler),
        ])
        .collect()
}

fn reads(fake: &Fake) -> Vec<Step> {
    fake.steps
        .iter()
        .filter(|step| {
            matches!(
                step,
                Step::ReadEffect(..)
                    | Step::ReadTransparentTexture(..)
                    | Step::ReadPointSampler(..)
            )
        })
        .cloned()
        .collect()
}

fn device_steps(fake: &Fake) -> Vec<Step> {
    fake.steps
        .iter()
        .filter(|step| matches!(step, Step::DeviceType(_)))
        .cloned()
        .collect()
}

fn cleanup(fake: &Fake) -> bool {
    fake.steps.ends_with(&[
        Step::LeaveContext,
        Step::ProfileEnd(PROFILE_SHADER),
        Step::ProfileEnd(PROFILE_INIT),
    ])
}

fn expected_opengl_success_steps() -> Vec<Step> {
    vec![
        Step::ProfileStart(PROFILE_INIT),
        Step::CreateGraphics(OVI, GS_SUCCESS),
        Step::StoreMemoryHook,
        Step::StoreSdrWhiteLevel(300.0f32.to_bits()),
        Step::StoreHdrNominalPeakLevel(1000.0f32.to_bits()),
        Step::ProfileStart(PROFILE_SHADER),
        Step::EnterContext(Some(GRAPHICS)),
        Step::FindDataFile(DEFAULT_FILE, DEFAULT_FILE),
        Step::CreateEffectFromFile(DEFAULT_FILE, Some(1)),
        Step::StoreEffect(Effect::Default, Some(1)),
        Step::FreeFile(DEFAULT_FILE),
        Step::DeviceType(GS_DEVICE_OPENGL),
        Step::FindDataFile(DEFAULT_RECT_FILE, DEFAULT_RECT_FILE),
        Step::CreateEffectFromFile(DEFAULT_RECT_FILE, Some(2)),
        Step::StoreEffect(Effect::DefaultRect, Some(2)),
        Step::FreeFile(DEFAULT_RECT_FILE),
        Step::FindDataFile(OPAQUE_FILE, OPAQUE_FILE),
        Step::CreateEffectFromFile(OPAQUE_FILE, Some(3)),
        Step::StoreEffect(Effect::Opaque, Some(3)),
        Step::FreeFile(OPAQUE_FILE),
        Step::FindDataFile(SOLID_FILE, SOLID_FILE),
        Step::CreateEffectFromFile(SOLID_FILE, Some(4)),
        Step::StoreEffect(Effect::Solid, Some(4)),
        Step::FreeFile(SOLID_FILE),
        Step::FindDataFile(REPEAT_FILE, REPEAT_FILE),
        Step::CreateEffectFromFile(REPEAT_FILE, Some(5)),
        Step::StoreEffect(Effect::Repeat, Some(5)),
        Step::FreeFile(REPEAT_FILE),
        Step::FindDataFile(CONVERSION_FILE, CONVERSION_FILE),
        Step::CreateEffectFromFile(CONVERSION_FILE, Some(6)),
        Step::StoreEffect(Effect::Conversion, Some(6)),
        Step::FreeFile(CONVERSION_FILE),
        Step::FindDataFile(BICUBIC_FILE, BICUBIC_FILE),
        Step::CreateEffectFromFile(BICUBIC_FILE, Some(7)),
        Step::StoreEffect(Effect::Bicubic, Some(7)),
        Step::FreeFile(BICUBIC_FILE),
        Step::FindDataFile(LANCZOS_FILE, LANCZOS_FILE),
        Step::CreateEffectFromFile(LANCZOS_FILE, Some(8)),
        Step::StoreEffect(Effect::Lanczos, Some(8)),
        Step::FreeFile(LANCZOS_FILE),
        Step::FindDataFile(AREA_FILE, AREA_FILE),
        Step::CreateEffectFromFile(AREA_FILE, Some(9)),
        Step::StoreEffect(Effect::Area, Some(9)),
        Step::FreeFile(AREA_FILE),
        Step::FindDataFile(BILINEAR_LOWRES_FILE, BILINEAR_LOWRES_FILE),
        Step::CreateEffectFromFile(BILINEAR_LOWRES_FILE, Some(10)),
        Step::StoreEffect(Effect::BilinearLowres, Some(10)),
        Step::FreeFile(BILINEAR_LOWRES_FILE),
        Step::FindDataFile(PREMULTIPLIED_ALPHA_FILE, PREMULTIPLIED_ALPHA_FILE),
        Step::CreateEffectFromFile(PREMULTIPLIED_ALPHA_FILE, Some(11)),
        Step::StoreEffect(Effect::PremultipliedAlpha, Some(11)),
        Step::FreeFile(PREMULTIPLIED_ALPHA_FILE),
        Step::CreatePointSampler(POINT_SAMPLER_VALUE, Some(SAMPLER)),
        Step::StorePointSampler(Some(SAMPLER)),
        Step::CreateTransparentTexture {
            width: 2,
            height: 2,
            format: GsColorFormat::Rgba,
            levels: 1,
            data: [0u8; 16],
            flags: 0,
            returned: Some(TEXTURE),
        },
        Step::StoreTransparentTexture(Some(TEXTURE)),
        Step::ReadEffect(Effect::Default, Some(1)),
        Step::DeviceType(GS_DEVICE_OPENGL),
        Step::ReadEffect(Effect::DefaultRect, Some(2)),
        Step::ReadEffect(Effect::Opaque, Some(3)),
        Step::ReadEffect(Effect::Solid, Some(4)),
        Step::ReadEffect(Effect::Conversion, Some(6)),
        Step::ReadEffect(Effect::PremultipliedAlpha, Some(11)),
        Step::ReadTransparentTexture(Some(TEXTURE)),
        Step::ReadPointSampler(Some(SAMPLER)),
        Step::LeaveContext,
        Step::ProfileEnd(PROFILE_SHADER),
        Step::ProfileEnd(PROFILE_INIT),
    ]
}

#[test]
fn create_graphics_failure_maps_the_code_and_stops() {
    let cases = [
        (GS_ERROR_MODULE_NOT_FOUND, OBS_VIDEO_MODULE_NOT_FOUND),
        (GS_ERROR_NOT_SUPPORTED, OBS_VIDEO_NOT_SUPPORTED),
        (-1, OBS_VIDEO_FAIL),
        (1, OBS_VIDEO_FAIL),
        (-4, OBS_VIDEO_FAIL),
    ];

    for (code, want) in cases {
        let mut fake = Fake::default().with_create(code);
        assert_eq!(init_graphics(&mut fake, OVI), want);
        assert_eq!(
            fake.steps,
            vec![
                Step::ProfileStart(PROFILE_INIT),
                Step::CreateGraphics(OVI, code),
                Step::ProfileEnd(PROFILE_INIT),
            ]
        );
        assert_eq!(fake.graphics, None);
        assert!(!fake.memory_hook);
        assert_eq!(fake.sdr_white_level, None);
        assert_eq!(fake.hdr_nominal_peak_level, None);
        assert_eq!(fake.effects, [None; 11]);
        assert_eq!(fake.point_sampler, None);
        assert_eq!(fake.transparent_texture, None);
        assert_eq!(fake.device_calls, 0);
    }
}

#[test]
fn success_loads_every_resource_in_the_exact_order() {
    let mut fake = Fake::default();
    assert_eq!(init_graphics(&mut fake, OVI), OBS_VIDEO_SUCCESS);
    assert_eq!(fake.steps, expected_opengl_success_steps());

    assert_eq!(fake.graphics, Some(GRAPHICS));
    assert!(fake.memory_hook);
    assert_eq!(
        fake.sdr_white_level.map(f32::to_bits),
        Some(300.0f32.to_bits())
    );
    assert_eq!(
        fake.hdr_nominal_peak_level.map(f32::to_bits),
        Some(1000.0f32.to_bits())
    );
    assert_eq!(
        fake.effects,
        [
            Some(1),
            Some(2),
            Some(3),
            Some(4),
            Some(5),
            Some(6),
            Some(7),
            Some(8),
            Some(9),
            Some(10),
            Some(11)
        ]
    );
    assert_eq!(fake.point_sampler, Some(SAMPLER));
    assert_eq!(fake.transparent_texture, Some(TEXTURE));
    assert_eq!(fake.device_calls, 2);
    assert_eq!(
        reads(&fake),
        expected_reads(
            [Some(1), Some(2), Some(3), Some(4), Some(6), Some(11)],
            Some(TEXTURE),
            Some(SAMPLER),
        )
    );
}

#[derive(Debug, Clone, Copy)]
enum Failure {
    File(&'static CStr, Effect),
    Sampler,
    Texture,
}

impl Failure {
    /// The slot value the failed run stores for `which`.
    fn slot(self, which: Effect) -> Option<usize> {
        match self {
            Failure::File(_, failed) if failed == which => None,
            Failure::File(..) | Failure::Sampler | Failure::Texture => Some(which as usize + 1),
        }
    }

    fn sampler(self) -> Option<usize> {
        match self {
            Failure::Sampler => None,
            Failure::File(..) | Failure::Texture => Some(SAMPLER),
        }
    }

    fn texture(self) -> Option<usize> {
        match self {
            Failure::Texture => None,
            Failure::File(..) | Failure::Sampler => Some(TEXTURE),
        }
    }
}

#[test]
fn each_checked_resource_failure_fails_without_skipping_or_rollback() {
    for failure in [
        Failure::File(DEFAULT_FILE, Effect::Default),
        Failure::File(DEFAULT_RECT_FILE, Effect::DefaultRect),
        Failure::File(OPAQUE_FILE, Effect::Opaque),
        Failure::File(SOLID_FILE, Effect::Solid),
        Failure::File(CONVERSION_FILE, Effect::Conversion),
        Failure::File(PREMULTIPLIED_ALPHA_FILE, Effect::PremultipliedAlpha),
        Failure::Sampler,
        Failure::Texture,
    ] {
        check_checked_failure(failure);
    }
}

fn check_checked_failure(failure: Failure) {
    let success_len = expected_opengl_success_steps().len();
    let mut fake = match failure {
        Failure::File(file, _) => Fake::default().failing(file),
        Failure::Sampler => Fake::default().without_sampler(),
        Failure::Texture => Fake::default().without_texture(),
    };
    assert_eq!(init_graphics(&mut fake, OVI), OBS_VIDEO_FAIL);

    // Every required slot is read once in order, even after an earlier None;
    // neither creation was skipped, and cleanup still ran.
    assert_eq!(
        reads(&fake),
        expected_reads(
            [
                failure.slot(Effect::Default),
                failure.slot(Effect::DefaultRect),
                failure.slot(Effect::Opaque),
                failure.slot(Effect::Solid),
                failure.slot(Effect::Conversion),
                failure.slot(Effect::PremultipliedAlpha),
            ],
            failure.texture(),
            failure.sampler(),
        )
    );
    assert_eq!(
        device_steps(&fake),
        vec![
            Step::DeviceType(GS_DEVICE_OPENGL),
            Step::DeviceType(GS_DEVICE_OPENGL)
        ]
    );
    assert!(cleanup(&fake));
    assert_eq!(fake.steps.len(), success_len);

    // Nothing is rolled back: the device, hook, levels, unaffected resources
    // and the two creations stay stored.
    assert_eq!(fake.graphics, Some(GRAPHICS));
    assert!(fake.memory_hook);
    assert_eq!(
        fake.sdr_white_level.map(f32::to_bits),
        Some(300.0f32.to_bits())
    );
    assert_eq!(
        fake.hdr_nominal_peak_level.map(f32::to_bits),
        Some(1000.0f32.to_bits())
    );
    for which in ALL_EFFECTS {
        assert_eq!(fake.slot(which), failure.slot(which), "{which:?}");
    }
    assert_eq!(fake.point_sampler, failure.sampler());
    assert_eq!(fake.transparent_texture, failure.texture());
    assert_failed_creation(&fake, failure);
}

fn assert_failed_creation(fake: &Fake, failure: Failure) {
    match failure {
        Failure::File(file, which) => {
            assert!(fake.steps.contains(&Step::CreateEffectFromFile(file, None)));
            assert!(fake.steps.contains(&Step::StoreEffect(which, None)));
            assert_eq!(
                fake.steps
                    .iter()
                    .filter(|step| **step == Step::FreeFile(file))
                    .count(),
                1,
                "{file:?} is freed even after a failed creation"
            );
        }
        Failure::Sampler => {
            assert!(
                fake.steps
                    .contains(&Step::CreatePointSampler(POINT_SAMPLER_VALUE, None))
            );
            assert!(fake.steps.contains(&Step::StorePointSampler(None)));
            assert!(fake.steps.contains(&Step::CreateTransparentTexture {
                width: 2,
                height: 2,
                format: GsColorFormat::Rgba,
                levels: 1,
                data: [0u8; 16],
                flags: 0,
                returned: Some(TEXTURE),
            }));
            assert!(
                fake.steps
                    .contains(&Step::StoreTransparentTexture(Some(TEXTURE)))
            );
        }
        Failure::Texture => {
            assert!(fake.steps.contains(&Step::CreatePointSampler(
                POINT_SAMPLER_VALUE,
                Some(SAMPLER)
            )));
            assert!(fake.steps.contains(&Step::StorePointSampler(Some(SAMPLER))));
            assert!(fake.steps.contains(&Step::CreateTransparentTexture {
                width: 2,
                height: 2,
                format: GsColorFormat::Rgba,
                levels: 1,
                data: [0u8; 16],
                flags: 0,
                returned: None,
            }));
            assert!(fake.steps.contains(&Step::StoreTransparentTexture(None)));
        }
    }
}

#[test]
fn unchecked_effect_failures_still_return_success() {
    for (which, file) in UNCHECKED {
        let mut fake = Fake::default().failing(file);
        assert_eq!(init_graphics(&mut fake, OVI), OBS_VIDEO_SUCCESS);
        for candidate in ALL_EFFECTS {
            let want = if candidate == which {
                None
            } else {
                Some(candidate as usize + 1)
            };
            assert_eq!(fake.slot(candidate), want, "{which:?}/{candidate:?}");
        }
        assert_eq!(
            reads(&fake),
            expected_reads(
                [Some(1), Some(2), Some(3), Some(4), Some(6), Some(11)],
                Some(TEXTURE),
                Some(SAMPLER),
            )
        );
        assert!(cleanup(&fake));
        assert!(fake.steps.contains(&Step::CreateEffectFromFile(file, None)));
        assert!(fake.steps.contains(&Step::StoreEffect(which, None)));
        assert_eq!(
            fake.steps
                .iter()
                .filter(|step| **step == Step::FreeFile(file))
                .count(),
            1
        );
    }

    let mut fake = Fake::default();
    for (_, file) in UNCHECKED {
        fake = fake.failing(file);
    }
    assert_eq!(init_graphics(&mut fake, OVI), OBS_VIDEO_SUCCESS);
    for (which, _) in UNCHECKED {
        assert_eq!(fake.slot(which), None);
    }
    for (which, want) in [
        (Effect::Default, Some(1)),
        (Effect::DefaultRect, Some(2)),
        (Effect::Opaque, Some(3)),
        (Effect::Solid, Some(4)),
        (Effect::Conversion, Some(6)),
        (Effect::PremultipliedAlpha, Some(11)),
    ] {
        assert_eq!(fake.slot(which), want);
    }
    assert!(cleanup(&fake));
}

#[test]
fn second_opengl_check_is_independent_and_skips_default_rect_when_not_opengl() {
    let mut fake = Fake::default()
        .with_devices(GS_DEVICE_OPENGL, 2)
        .failing(DEFAULT_RECT_FILE);
    assert_eq!(init_graphics(&mut fake, OVI), OBS_VIDEO_SUCCESS);

    assert_eq!(
        device_steps(&fake),
        vec![Step::DeviceType(GS_DEVICE_OPENGL), Step::DeviceType(2)]
    );
    assert_eq!(fake.slot(Effect::DefaultRect), None);
    assert!(
        fake.steps
            .contains(&Step::FindDataFile(DEFAULT_RECT_FILE, DEFAULT_RECT_FILE))
    );
    assert!(
        fake.steps
            .contains(&Step::CreateEffectFromFile(DEFAULT_RECT_FILE, None))
    );
    assert!(
        fake.steps
            .contains(&Step::StoreEffect(Effect::DefaultRect, None))
    );
    assert_eq!(
        reads(&fake),
        expected_reads(
            [Some(1), None, Some(3), Some(4), Some(6), Some(11)],
            Some(TEXTURE),
            Some(SAMPLER),
        )
        .into_iter()
        .filter(|step| !matches!(step, Step::ReadEffect(Effect::DefaultRect, _)))
        .collect::<Vec<_>>()
    );
    assert!(cleanup(&fake));
}

#[test]
fn second_opengl_check_reads_default_rect_even_without_opengl_load() {
    let mut fake = Fake::default()
        .with_devices(2, GS_DEVICE_OPENGL)
        .failing(DEFAULT_RECT_FILE);
    assert_eq!(init_graphics(&mut fake, OVI), OBS_VIDEO_FAIL);

    assert_eq!(
        device_steps(&fake),
        vec![Step::DeviceType(2), Step::DeviceType(GS_DEVICE_OPENGL)]
    );
    assert!(
        !fake
            .steps
            .iter()
            .any(|step| matches!(step, Step::FindDataFile(file, _) if *file == DEFAULT_RECT_FILE))
    );
    assert!(!fake.steps.iter().any(
        |step| matches!(step, Step::CreateEffectFromFile(file, _) if *file == DEFAULT_RECT_FILE)
    ));
    assert!(
        !fake
            .steps
            .iter()
            .any(|step| matches!(step, Step::StoreEffect(Effect::DefaultRect, _)))
    );
    assert_eq!(fake.slot(Effect::DefaultRect), None);
    assert_eq!(
        fake.steps
            .iter()
            .filter(|step| matches!(step, Step::CreateEffectFromFile(..)))
            .count(),
        10
    );
    assert_eq!(
        reads(&fake),
        expected_reads(
            [Some(1), None, Some(3), Some(4), Some(6), Some(11)],
            Some(TEXTURE),
            Some(SAMPLER),
        )
    );
    assert!(cleanup(&fake));
}

#[test]
fn non_opengl_on_both_checks_skips_default_rect_and_succeeds() {
    let mut fake = Fake::default().with_devices(2, 2);
    assert_eq!(init_graphics(&mut fake, OVI), OBS_VIDEO_SUCCESS);

    assert_eq!(
        device_steps(&fake),
        vec![Step::DeviceType(2), Step::DeviceType(2)]
    );
    assert!(
        !fake
            .steps
            .iter()
            .any(|step| matches!(step, Step::FindDataFile(file, _) if *file == DEFAULT_RECT_FILE))
    );
    assert!(!fake.steps.iter().any(
        |step| matches!(step, Step::CreateEffectFromFile(file, _) if *file == DEFAULT_RECT_FILE)
    ));
    assert!(
        !fake
            .steps
            .iter()
            .any(|step| matches!(step, Step::ReadEffect(Effect::DefaultRect, _)))
    );
    assert_eq!(fake.slot(Effect::DefaultRect), None);
    assert_eq!(
        reads(&fake),
        expected_reads(
            [Some(1), None, Some(3), Some(4), Some(6), Some(11)],
            Some(TEXTURE),
            Some(SAMPLER),
        )
        .into_iter()
        .filter(|step| !matches!(step, Step::ReadEffect(Effect::DefaultRect, _)))
        .collect::<Vec<_>>()
    );
    assert!(cleanup(&fake));
}
