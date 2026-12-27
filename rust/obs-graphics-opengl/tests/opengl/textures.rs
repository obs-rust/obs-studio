//! Textures, samplers and staging surfaces against the C: the same GL calls in
//! the same order, the same log and the same results, also when any one of the
//! calls fails.

use core::ffi::{c_int, c_uint, c_void};
use core::ptr;

use obs_c_oracle::gl_textures::{
    CHECKED, CHECKED_FRAMEBUFFER, GlTextures, RELEASE, RELEASE_FRAMEBUFFER,
};

use super::gl_port::gl::glad::GLAD_GL_EXT_texture_filter_anisotropic;
use super::gl_port::samplers::gs_sampler_info;
use super::gl_port_textures::PORT;
use super::recorder::{Failure, Recording, TOO_MANY_ERRORS, assert_same, note, record};

const GS_A8: c_int = 1;
pub const GS_RGBA: c_int = 3;
const GS_BGRA: c_int = 5;
const GS_RGBA32F: c_int = 10;
pub const GS_DXT1: c_int = 15;
pub const GS_DXT5: c_int = 17;
const GS_RGBA_UNORM: c_int = 19;
/// With `GS_UNKNOWN`, and one that is none.
const ALL_FORMATS: core::ops::RangeInclusive<c_int> = 0..=23;

const GS_BUILD_MIPMAPS: u32 = 1;
pub const GS_DYNAMIC: u32 = 2;
const GS_RENDER_TARGET: u32 = 4;
const GS_GL_DUMMYTEX: u32 = 8;

/// `enum copy_type`
pub const COPY_ARB: c_int = 0;
pub const COPY_NV: c_int = 1;
pub const COPY_FRAMEBUFFER: c_int = 2;

type Handle = *mut c_void;
type Steps<'a> = &'a dyn Fn(&GlTextures, Handle);

fn run(
    api: &GlTextures,
    checked: bool,
    copy_type: c_int,
    failure: Option<Failure>,
    steps: Steps<'_>,
) -> Recording {
    record(checked, failure, || {
        // SAFETY: a new device, freed after its last use.
        unsafe {
            let device = (api.device_new)(copy_type);
            steps(api, device);
            (api.device_free)(device);
        }
    })
}

/// Returns the number of calls.
fn compare_run(
    checked: bool,
    copy_type: c_int,
    failure: Option<Failure>,
    steps: Steps<'_>,
) -> usize {
    let context = format!("checked {checked}, copy type {copy_type}, {failure:?}");
    let port = run(&PORT, checked, copy_type, failure, steps);
    let api = if checked { CHECKED } else { RELEASE };
    let c = run(&api, checked, copy_type, failure, steps);
    assert_same(&context, port, &c);
    c.calls
}

/// Compares the steps without a failure, in both builds.
fn compare(copy_type: c_int, steps: Steps<'_>) {
    for checked in [false, true] {
        compare_run(checked, copy_type, None, steps);
    }
}

/// Compares the steps without a failure, and with each call failing. Returns
/// the number of runs.
fn compare_failures(copy_type: c_int, steps: Steps<'_>) -> usize {
    let mut runs = 0;
    for checked in [false, true] {
        let calls = compare_run(checked, copy_type, None, steps);
        for call in 0..calls {
            for errors in [1, TOO_MANY_ERRORS] {
                let failure = Some(Failure { call, errors });
                compare_run(checked, copy_type, failure, steps);
            }
        }
        runs += 1 + 2 * calls;
    }
    runs
}

/// Images that differ, each large enough for the largest one here.
struct Images(Vec<Vec<u8>>);

impl Images {
    fn new(count: usize) -> Self {
        Self((1..=count).map(|i| vec![i as u8; 4096]).collect())
    }

    /// The pointers; every third is null, as a caller may leave one out.
    fn pointers(&self) -> Vec<*const u8> {
        self.0
            .iter()
            .enumerate()
            .map(|(i, image)| {
                if i % 3 == 2 {
                    ptr::null()
                } else {
                    image.as_ptr()
                }
            })
            .collect()
    }
}

/// What every function says about a texture, the ones for other types too.
fn use_texture(api: &GlTextures, texture: Handle) {
    // SAFETY: a live handle, and out parameters.
    unsafe {
        note(format!(
            "type {}, format {} {}, size {} {}, cube {}, rect {}",
            (api.get_texture_type)(texture),
            (api.texture_get_color_format)(texture),
            (api.cubetexture_get_color_format)(texture),
            (api.texture_get_width)(texture),
            (api.texture_get_height)(texture),
            (api.cubetexture_get_size)(texture),
            (api.texture_is_rect)(texture),
        ));
        let object = (api.texture_get_obj)(texture).cast::<c_uint>();
        note(format!("object {:?}", object.as_ref()));
        for _ in 0..2 {
            let (mut address, mut pitch) = (ptr::null_mut(), 0);
            if (api.texture_map)(texture, &raw mut address, &raw mut pitch) {
                // Room for a pixel, unless GL knows no such format.
                if pitch > 0 {
                    address.write(0x11);
                }
                note(format!("pitch {pitch}"));
            }
            (api.texture_unmap)(texture);
        }
    }
}

#[test]
fn flat_textures_make_the_same_calls() {
    let images = Images::new(4);
    let pointers = images.pointers();
    let mut runs = 0;
    for format in ALL_FORMATS {
        for (width, height) in [(1, 1), (5, 3), (8, 8)] {
            for flags in [
                0,
                GS_DYNAMIC,
                GS_GL_DUMMYTEX,
                GS_GL_DUMMYTEX | GS_DYNAMIC,
                GS_RENDER_TARGET | GS_BUILD_MIPMAPS,
            ] {
                for levels in 0..3 {
                    for data in [ptr::null(), pointers.as_ptr()] {
                        let steps: Steps<'_> = &|api, device| {
                            // SAFETY: live handles, and as many images as levels.
                            unsafe {
                                let texture = (api.texture_create)(
                                    device, width, height, format, levels, data, flags,
                                );
                                note(format!("created {}", !texture.is_null()));
                                if !texture.is_null() {
                                    use_texture(api, texture);
                                }
                                (api.texture_destroy)(texture);
                            }
                        };
                        compare(COPY_ARB, steps);
                        if [GS_A8, GS_DXT1].contains(&format) && width == 5 {
                            runs += compare_failures(COPY_ARB, steps);
                        }
                    }
                }
            }
        }
    }
    assert!(runs > 3000, "{runs}");
}

#[test]
fn volume_and_cube_textures_make_the_same_calls() {
    let images = Images::new(6 * 4);
    let pointers = images.pointers();
    let mut runs = 0;
    for format in ALL_FORMATS {
        for cube in [false, true] {
            // `compressed_images_have_their_size` has these.
            if (GS_DXT1..=GS_DXT5).contains(&format) {
                continue;
            }
            for flags in [0, GS_DYNAMIC, GS_GL_DUMMYTEX, GS_GL_DUMMYTEX | GS_DYNAMIC] {
                for (size, levels) in [(1, 0), (5, 2), (8, 0), (8, 1)] {
                    for data in [ptr::null(), pointers.as_ptr()] {
                        let steps: Steps<'_> = &|api, device| {
                            // SAFETY: live handles, and enough images.
                            unsafe {
                                let texture = if cube {
                                    (api.cubetexture_create)(
                                        device, size, format, levels, data, flags,
                                    )
                                } else {
                                    // Shallow, or deeper than the other sides.
                                    let depth = if size == 1 { 9 } else { size.div_ceil(3) };
                                    (api.voltexture_create)(
                                        device, size, 4, depth, format, levels, data, flags,
                                    )
                                };
                                note(format!("created {}", !texture.is_null()));
                                if !texture.is_null() {
                                    use_texture(api, texture);
                                }
                                if cube {
                                    (api.cubetexture_destroy)(texture);
                                } else {
                                    (api.voltexture_destroy)(texture);
                                }
                            }
                        };
                        compare(COPY_ARB, steps);
                        if format == GS_RGBA && size == 5 {
                            runs += compare_failures(COPY_ARB, steps);
                        }
                    }
                }
            }
        }
    }
    assert!(runs > 700, "{runs}");
}

/// Compressed volumes and cubes tell GL the size of their 4x4 blocks, partial
/// ones included. The C used to take the GL format of a volume for an
/// `enum gs_color_format` and get 0, and left the partial blocks out of a
/// cube's first level (#7908).
#[test]
fn compressed_images_have_their_size() {
    // Every call without the size, and the sizes.
    let split = |mut recording: Recording| {
        let mut sizes = Vec::new();
        for line in &mut recording.trace {
            if line.starts_with("glCompressedTexImage") {
                let mut args: Vec<_> = line.split(", ").map(str::to_owned).collect();
                let size = args.remove(args.len() - 2);
                sizes.push(size.parse::<u32>().unwrap());
                *line = args.join(", ");
            }
        }
        (recording, sizes)
    };
    let sizes = |steps: Steps<'_>| {
        let (c, c_sizes) = split(run(&CHECKED, true, COPY_ARB, None, steps));
        let (port, port_sizes) = split(run(&PORT, true, COPY_ARB, None, steps));
        assert_same("compressed images", port, &c);
        (c_sizes, port_sizes)
    };
    for (format, block) in [(GS_DXT1, 8), (GS_DXT1 + 1, 16), (GS_DXT5, 16)] {
        for flags in [0, GS_DYNAMIC, GS_GL_DUMMYTEX] {
            let (c, port) = sizes(&|api, device| {
                // SAFETY: live handles.
                unsafe {
                    let texture =
                        (api.voltexture_create)(device, 8, 8, 4, format, 0, ptr::null(), flags);
                    (api.voltexture_destroy)(texture);
                }
            });
            // 8x8x4, 4x4x2, 2x2x1 and 1x1x1 pixels.
            let mut expected = [4 * 4, 2, 1, 1].map(|blocks| blocks * block).to_vec();
            if flags == GS_GL_DUMMYTEX {
                expected.truncate(1);
            }
            assert_eq!(port, expected);
            assert_eq!(c, expected, "{format} {flags}");
        }
        for size in [1u32, 4, 5, 8] {
            let (c, port) = sizes(&|api, device| {
                // SAFETY: live handles.
                unsafe {
                    let texture = (api.cubetexture_create)(device, size, format, 1, ptr::null(), 0);
                    (api.cubetexture_destroy)(texture);
                }
            });
            let blocks = size.div_ceil(4).pow(2);
            assert_eq!(port, [blocks * block; 6]);
            assert_eq!(c, port, "{format} {size}");
        }
    }
}

/// Of a copy: to, from and size.
type Region = [(u32, u32); 3];

fn copy_steps(api: &GlTextures, device: Handle, formats: (c_int, c_int), regions: &[Region]) {
    // SAFETY: live handles.
    unsafe {
        let from = (api.texture_create)(device, 8, 6, formats.0, 1, ptr::null(), 0);
        let to = (api.texture_create)(device, 7, 9, formats.1, 1, ptr::null(), 0);
        for &[(dst_x, dst_y), (src_x, src_y), (width, height)] in regions {
            (api.copy_texture_region)(device, to, dst_x, dst_y, from, src_x, src_y, width, height);
        }
        (api.copy_texture)(device, from, to);
        (api.texture_destroy)(from);
        (api.texture_destroy)(to);
    }
}

#[test]
fn copies_make_the_same_calls() {
    let regions = [
        [(0, 0), (0, 0), (0, 0)],
        [(0, 0), (1, 0), (0, 0)],
        [(2, 3), (1, 1), (5, 5)],
        [(2, 3), (1, 1), (6, 5)],
        [(2, 4), (1, 1), (5, 6)],
        // Outside of the textures, where the unsigned size wraps around
        [(8, 0), (0, 0), (1, 1)],
        [(0, 0), (9, 0), (0, 1)],
    ];
    for copy_type in [COPY_ARB, COPY_NV, COPY_FRAMEBUFFER] {
        for formats in [
            (GS_RGBA, GS_RGBA),
            (GS_RGBA, GS_RGBA_UNORM),
            (GS_BGRA, GS_RGBA),
            (GS_A8, GS_A8),
        ] {
            // Different sizes of one texture replace its framebuffer.
            compare(copy_type, &|api, device| {
                copy_steps(api, device, formats, &regions);
            });
            let same_size = [[(1, 1), (0, 0), (3, 3)], [(2, 2), (1, 0), (3, 3)]];
            let runs = compare_failures(copy_type, &|api, device| {
                copy_steps(api, device, formats, &same_size);
            });
            assert!(runs >= 50, "{runs}");
        }
        compare(copy_type, &|api, device| {
            // SAFETY: live handles or null.
            unsafe {
                let flat = (api.texture_create)(device, 4, 4, GS_RGBA, 1, ptr::null(), 0);
                let cube = (api.cubetexture_create)(device, 4, GS_RGBA, 1, ptr::null(), 0);
                for (to, from) in [
                    (flat, ptr::null_mut()),
                    (ptr::null_mut(), flat),
                    (ptr::null_mut(), ptr::null_mut()),
                    (flat, cube),
                    (cube, flat),
                    (flat, flat),
                ] {
                    (api.copy_texture)(device, to, from);
                }
                (api.texture_destroy)(flat);
                (api.cubetexture_destroy)(cube);
            }
        });
    }
}

#[test]
fn a_copy_needs_the_same_format() {
    for from in ALL_FORMATS {
        for to in ALL_FORMATS {
            compare(COPY_ARB, &|api, device| {
                copy_steps(api, device, (from, to), &[]);
            });
        }
    }
}

/// `device_copy_texture` through a framebuffer keeps one per texture, and
/// deletes it with the texture (#7909).
#[test]
fn a_framebuffer_per_size_is_not_leaked() {
    let steps: Steps<'_> = &|api, device| {
        let sizes = [(3, 3), (4, 4), (3, 3)].map(|size| [(0, 0), (0, 0), size]);
        copy_steps(api, device, (GS_RGBA, GS_RGBA), &sizes);
    };
    for (name, api) in [
        ("C release", RELEASE),
        ("C checked", CHECKED),
        ("port", PORT),
    ] {
        let checked = name == "C checked";
        let recording = run(&api, checked, COPY_FRAMEBUFFER, None, steps);
        assert!(recording.leaked.is_empty(), "{name}: {recording:#?}");
    }
    compare(COPY_FRAMEBUFFER, steps);
}

/// A region copy reads through the source's one framebuffer, made for the
/// whole texture, whatever the size of the region. When the source is the
/// texture being drawn to, that framebuffer is the draw framebuffer, and a
/// copy must not delete it: GL would draw to the default framebuffer then,
/// and the device would not bind it again for the same target (#7909).
#[test]
fn a_region_copy_keeps_the_draw_framebuffer() {
    for (checked, api, hooks) in [
        (false, RELEASE, RELEASE_FRAMEBUFFER),
        (true, CHECKED, CHECKED_FRAMEBUFFER),
    ] {
        let states = core::cell::RefCell::new(Vec::new());
        let recording = run(&api, checked, COPY_FRAMEBUFFER, None, &|api, device| {
            // SAFETY: live handles.
            unsafe {
                let from = (api.texture_create)(device, 8, 6, GS_RGBA, 1, ptr::null(), 0);
                let to = (api.texture_create)(device, 7, 9, GS_RGBA, 1, ptr::null(), 0);
                (api.copy_texture_region)(device, to, 0, 0, from, 0, 0, 3, 3);
                (hooks.use_texture_fbo)(device, from);
                for size in [(3, 3), (4, 4), (0, 0), (2, 5)] {
                    (api.copy_texture_region)(device, to, 0, 0, from, 0, 0, size.0, size.1);
                    states.borrow_mut().push((hooks.device_has_fbo)(device));
                }
                (api.texture_destroy)(from);
                (api.texture_destroy)(to);
            }
        });
        assert_eq!(*states.borrow(), [true; 4], "checked {checked}");
        let made = recording
            .trace
            .iter()
            .filter(|line| line.starts_with("glGenFramebuffers"))
            .count();
        let deleted_early = recording
            .trace
            .iter()
            .take_while(|line| !line.starts_with("glDeleteTextures"))
            .any(|line| line.starts_with("glDeleteFramebuffers"));
        assert_eq!(made, 1, "checked {checked}: {recording:#?}");
        assert!(!deleted_early, "checked {checked}: {recording:#?}");
        assert!(
            recording.leaked.is_empty(),
            "checked {checked}: {recording:#?}"
        );
    }
    // The port reads through the same framebuffer.
    compare(COPY_FRAMEBUFFER, &|api, device| {
        let sizes = [(3, 3), (4, 4), (0, 0), (2, 5)].map(|size| [(0, 0), (0, 0), size]);
        copy_steps(api, device, (GS_RGBA, GS_RGBA), &sizes);
    });
}

#[test]
fn staging_surfaces_make_the_same_calls() {
    let mut runs = 0;
    for macos in [false, true] {
        for format in ALL_FORMATS {
            let steps: Steps<'_> = &|api, device| {
                // The same but linear, if there is one.
                let other_format = match format {
                    GS_RGBA..=GS_BGRA => format + GS_RGBA_UNORM - GS_RGBA,
                    _ => GS_RGBA32F,
                };
                let stage = if macos {
                    api.stage_texture_macos
                } else {
                    api.stage_texture
                };
                // SAFETY: live handles or null, and out parameters.
                unsafe {
                    let surface = (api.stagesurface_create)(device, 5, 3, format);
                    let texture = (api.texture_create)(device, 5, 3, format, 1, ptr::null(), 0);
                    let narrow = (api.texture_create)(device, 4, 3, format, 1, ptr::null(), 0);
                    let low = (api.texture_create)(device, 5, 2, format, 1, ptr::null(), 0);
                    let other = (api.texture_create)(device, 5, 3, other_format, 1, ptr::null(), 0);
                    let cube = (api.cubetexture_create)(device, 5, GS_RGBA, 1, ptr::null(), 0);
                    for source in [texture, texture, narrow, low, other, cube, ptr::null_mut()] {
                        stage(device, surface, source);
                    }
                    stage(device, ptr::null_mut(), texture);
                    if !surface.is_null() {
                        note(format!(
                            "{} {} {}",
                            (api.stagesurface_get_width)(surface),
                            (api.stagesurface_get_height)(surface),
                            (api.stagesurface_get_color_format)(surface),
                        ));
                        let (mut address, mut pitch) = (ptr::null_mut(), 0);
                        if (api.stagesurface_map)(surface, &raw mut address, &raw mut pitch) {
                            note(format!("pitch {pitch}, content {}", *address));
                        }
                        (api.stagesurface_unmap)(surface);
                    }
                    (api.stagesurface_destroy)(surface);
                    for texture in [texture, narrow, low, other] {
                        (api.texture_destroy)(texture);
                    }
                    (api.cubetexture_destroy)(cube);
                }
            };
            compare(COPY_ARB, steps);
            if [GS_A8, GS_RGBA].contains(&format) {
                // The macOS variant too, when it gets no framebuffer (#7909).
                runs += compare_failures(COPY_ARB, steps);
            }
        }
    }
    // On macOS both rounds are the macOS variant, which makes fewer calls: 1000
    // runs there, 1048 elsewhere.
    assert!(runs >= 1000, "{runs}");
}

#[test]
fn samplers_make_the_same_calls() {
    let mut runs = 0;
    for extension in [0, 1] {
        // Loads the fake GL.
        record(false, None, || {});
        // SAFETY: no other test makes a sampler with the fake GL.
        unsafe { GLAD_GL_EXT_texture_filter_anisotropic = extension };
        for filter in -1..=9 {
            for address in -1..=5 {
                for max_anisotropy in [c_int::MIN, 0, 1, 8, 16, 17] {
                    let info = gs_sampler_info {
                        filter,
                        address_u: address,
                        address_v: (address + 1) % 5,
                        address_w: (address + 2) % 5,
                        max_anisotropy,
                        border_color: 0xff80_0301,
                    };
                    let steps: Steps<'_> = &|api, device| {
                        // SAFETY: live handles, and a live info.
                        unsafe {
                            let sampler =
                                (api.samplerstate_create)(device, (&raw const info).cast());
                            note(format!("created {}", !sampler.is_null()));
                            (api.samplerstate_destroy)(sampler);
                        }
                    };
                    compare(COPY_ARB, steps);
                    if filter == address {
                        runs += compare_failures(COPY_ARB, steps);
                    }
                }
            }
        }
    }
    assert!(runs > 3000, "{runs}");
}
