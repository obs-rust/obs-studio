//! Tier 1 for `make_video_info()` / `set_video_matrix()` (#6449): the safe
//! core in `obs_core::video_mix_info`, and the shims on Rust-owned structs.
use core::ffi::CStr;
use core::ptr;

use obs_core::ffi::video_mix_info::{
    MixMatrix, OutputInfo, make_video_info, obs_video_info, set_video_matrix_with,
};
use obs_core::video_mix_info::{
    CACHE_SIZE, OutputInfo as Info, VideoSettings, color_matrix, video_info,
};
use obs_graphics::matrix4::Matrix4;
use obs_graphics::vec4::Vec4;
use obs_media_io::video_io::{VideoColorspace, VideoFormat, VideoRangeType, format_is_yuv};
use obs_media_io::video_matrices::parameters_for_format;

const IDENTITY: [f32; 16] = [
    1.0, 0.0, 0.0, 0.0, //
    0.0, 1.0, 0.0, 0.0, //
    0.0, 0.0, 1.0, 0.0, //
    0.0, 0.0, 0.0, 1.0,
];

fn flat(m: Matrix4) -> [f32; 16] {
    let r = |v: Vec4| [v.x, v.y, v.z, v.w];
    let (x, y, z, t) = (r(m.x), r(m.y), r(m.z), r(m.t));
    [
        x[0], x[1], x[2], x[3], y[0], y[1], y[2], y[3], z[0], z[1], z[2], z[3], t[0], t[1], t[2],
        t[3],
    ]
}

fn rows(m: &[f32; 16]) -> Matrix4 {
    let v = |i: usize| Vec4::new(m[i * 4], m[i * 4 + 1], m[i * 4 + 2], m[i * 4 + 3]);
    Matrix4::new(v(0), v(1), v(2), v(3))
}

/// The inverted parameters with R and G swapped, built step by step.
fn expected(format: VideoFormat, cs: VideoColorspace, range: VideoRangeType) -> [f32; 16] {
    if !format_is_yuv(format) {
        return IDENTITY;
    }
    let params = rows(&parameters_for_format(cs, range, format).matrix);
    let mut inv = params.try_inv().unwrap_or(params);
    core::mem::swap(&mut inv.x, &mut inv.y);
    flat(inv)
}

fn bits(m: &[f32; 16]) -> [u32; 16] {
    m.map(f32::to_bits)
}

#[test]
fn every_format_colorspace_and_range_stores_the_swapped_inverse_or_identity() {
    for format in VideoFormat::ALL {
        for cs in VideoColorspace::ALL {
            for range in VideoRangeType::ALL {
                assert_eq!(
                    bits(&color_matrix(Some(format), Some(cs), Some(range))),
                    bits(&expected(format, cs, range)),
                    "{format:?} {cs:?} {range:?}"
                );
            }
        }
    }
}

#[test]
fn rgb_formats_store_the_identity() {
    for format in [
        VideoFormat::None,
        VideoFormat::Rgba,
        VideoFormat::Bgra,
        VideoFormat::Bgrx,
        VideoFormat::Y800,
    ] {
        assert!(!format_is_yuv(format));
        for cs in VideoColorspace::ALL {
            assert_eq!(
                color_matrix(Some(format), Some(cs), Some(VideoRangeType::Full)),
                IDENTITY
            );
        }
    }
    assert_eq!(
        color_matrix(
            None,
            Some(VideoColorspace::Cs709),
            Some(VideoRangeType::Partial)
        ),
        IDENTITY
    );
}

#[test]
fn nv12_709_partial_swaps_the_first_two_rows_of_the_inverse() {
    let m = color_matrix(
        Some(VideoFormat::Nv12),
        Some(VideoColorspace::Cs709),
        Some(VideoRangeType::Partial),
    );
    let params = rows(
        &parameters_for_format(
            VideoColorspace::Cs709,
            VideoRangeType::Partial,
            VideoFormat::Nv12,
        )
        .matrix,
    );
    let inv = params.try_inv().unwrap();
    assert_eq!(&m[0..4], &[inv.y.x, inv.y.y, inv.y.z, inv.y.w]);
    assert_eq!(&m[4..8], &[inv.x.x, inv.x.y, inv.x.z, inv.x.w]);
    assert_eq!(&m[8..12], &[inv.z.x, inv.z.y, inv.z.z, inv.z.w]);
    assert_eq!(&m[12..16], &[inv.t.x, inv.t.y, inv.t.z, inv.t.w]);
    assert_ne!(m, IDENTITY);
}

#[test]
fn an_unknown_range_reads_as_partial() {
    for format in VideoFormat::ALL {
        assert_eq!(
            bits(&color_matrix(
                Some(format),
                Some(VideoColorspace::Cs601),
                None
            )),
            bits(&expected(
                format,
                VideoColorspace::Cs601,
                VideoRangeType::Partial
            ))
        );
    }
}

#[test]
fn video_info_copies_the_output_values_and_sets_cache_size_six() {
    let settings = VideoSettings {
        output_format: 3,
        fps_num: 60000,
        fps_den: 1001,
        output_width: 1920,
        output_height: 1080,
        range: 2,
        colorspace: 4,
    };
    assert_eq!(
        video_info(&settings),
        Info {
            format: 3,
            fps_num: 60000,
            fps_den: 1001,
            width: 1920,
            height: 1080,
            range: 2,
            colorspace: 4,
            cache_size: CACHE_SIZE,
        }
    );
    assert_eq!(CACHE_SIZE, 6);
}

fn ovi() -> obs_video_info {
    obs_video_info {
        graphics_module: c"libobs-opengl".as_ptr(),
        fps_num: 30,
        fps_den: 1,
        base_width: 2560,
        base_height: 1440,
        output_width: 1280,
        output_height: 720,
        output_format: VideoFormat::I444 as i32,
        adapter: 3,
        gpu_conversion: true,
        colorspace: VideoColorspace::Srgb as i32,
        range: VideoRangeType::Full as i32,
        scale_type: 2,
    }
}

#[test]
fn make_video_info_fills_the_output_fields_and_names_it_video() {
    let mut vi = OutputInfo {
        name: c"before".as_ptr(),
        format: -7,
        fps_num: 1,
        fps_den: 2,
        width: 3,
        height: 4,
        cache_size: 99,
        colorspace: -1,
        range: -1,
    };
    let mut settings = ovi();
    let before = settings;
    // SAFETY: both structs are live and correctly laid out.
    unsafe { make_video_info(&mut vi, &mut settings) };
    // SAFETY: the shim stores a static C string.
    assert_eq!(unsafe { CStr::from_ptr(vi.name) }, c"video");
    assert_eq!(vi.format, VideoFormat::I444 as i32);
    assert_eq!((vi.fps_num, vi.fps_den), (30, 1));
    assert_eq!((vi.width, vi.height), (1280, 720));
    assert_eq!(vi.cache_size, 6);
    assert_eq!(vi.colorspace, VideoColorspace::Srgb as i32);
    assert_eq!(vi.range, VideoRangeType::Full as i32);
    assert_eq!(settings, before, "the video info is only read");
}

/// A Rust-owned 16-float slot standing in for the mix field.
struct Slot([f32; 16], usize);

impl MixMatrix for Slot {
    unsafe fn color_matrix(&mut self, video: *mut core::ffi::c_void) -> *mut f32 {
        assert_eq!(video.addr(), 0x1234);
        self.1 += 1;
        self.0.as_mut_ptr()
    }
}

#[test]
fn set_video_matrix_asks_for_the_mix_field_once_and_stores_sixteen_floats() {
    let mut slot = Slot([f32::NAN; 16], 0);
    let info = OutputInfo {
        name: ptr::null(),
        format: VideoFormat::P010 as i32,
        fps_num: 0,
        fps_den: 0,
        width: 0,
        height: 0,
        cache_size: 0,
        colorspace: VideoColorspace::Cs2100Pq as i32,
        range: VideoRangeType::Partial as i32,
    };
    // SAFETY: the slot answers with its own 16 floats; `info` is live.
    unsafe { set_video_matrix_with(&mut slot, ptr::without_provenance_mut(0x1234), &info) };
    assert_eq!(slot.1, 1);
    assert_eq!(
        bits(&slot.0),
        bits(&expected(
            VideoFormat::P010,
            VideoColorspace::Cs2100Pq,
            VideoRangeType::Partial
        ))
    );
}
