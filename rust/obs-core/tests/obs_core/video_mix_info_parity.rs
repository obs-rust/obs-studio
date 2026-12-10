//! Tier 3 for `make_video_info()` / `set_video_matrix()` (#6449): the
//! original C (`oracle_make_video_info` / `oracle_set_video_matrix`,
//! `oracle/video_mix_info.c`) and the Rust shims over the same inputs.
//! `set_video_matrix` runs on two real `struct obs_core_video_mix` fixtures
//! filled with 0x5a, the shim reaching its mix through the real
//! `obs-video-mix-info-fields.c.h` adapter; compared are the 16 floats bit
//! for bit and every other byte of the mix untouched. `make_video_info` runs
//! on two copies of one prefilled `struct video_output_info`; compared are
//! the name's text and every other field. The Rust mirrors' layout is
//! checked against the C's. Excluded: a colorspace outside
//! `enum video_colorspace` (the original inverts an uninitialized matrix).
use core::ffi::{CStr, c_char, c_int};
use core::mem::{offset_of, size_of};
use core::ptr;
use std::sync::Mutex;

use obs_core::ffi::video_mix_info::{
    Libobs, Mix, OutputInfo, make_video_info, obs_video_info, set_video_matrix,
    set_video_matrix_with,
};
use proptest::prelude::*;

unsafe extern "C" {
    fn oracle_vmi_reset();
    fn oracle_vmi_mix(index: usize) -> *mut Mix;
    fn oracle_vmi_matrix(index: usize, out: *mut f32);
    fn oracle_vmi_untouched(index: usize) -> bool;
    fn oracle_vmi_layout(out: *mut usize, max: usize) -> usize;
    fn oracle_make_video_info(vi: *mut OutputInfo, ovi: *mut obs_video_info);
    fn oracle_set_video_matrix(video: *mut Mix, info: *mut OutputInfo);
}

/// The fixture mixes are shared; one probe at a time.
static PROBE: Mutex<()> = Mutex::new(());

/// Formats one past each end of `enum video_format` included.
const FORMATS: core::ops::RangeInclusive<c_int> = -1..=26;
const COLORSPACES: core::ops::RangeInclusive<c_int> = 0..=5;
/// Ranges one past each end of `enum video_range_type` included.
const RANGES: core::ops::RangeInclusive<c_int> = -1..=3;

fn info(format: c_int, colorspace: c_int, range: c_int) -> OutputInfo {
    OutputInfo {
        name: ptr::null(),
        format,
        fps_num: 0,
        fps_den: 0,
        width: 0,
        height: 0,
        cache_size: 0,
        colorspace,
        range,
    }
}

/// Every field but the name (compared by text).
fn fields(i: &OutputInfo) -> (c_int, u32, u32, u32, u32, usize, c_int, c_int) {
    (
        i.format,
        i.fps_num,
        i.fps_den,
        i.width,
        i.height,
        i.cache_size,
        i.colorspace,
        i.range,
    )
}

fn matrix(index: usize) -> [u32; 16] {
    let mut out = [0f32; 16];
    // SAFETY: 16 writable floats.
    unsafe { oracle_vmi_matrix(index, out.as_mut_ptr()) };
    out.map(f32::to_bits)
}

/// Runs the original on fixture mix 0 and `rust` on fixture mix 1.
fn check_matrix(
    format: c_int,
    colorspace: c_int,
    range: c_int,
    rust: unsafe fn(*mut Mix, *mut OutputInfo),
) {
    let _g = PROBE.lock().unwrap_or_else(|e| e.into_inner());
    let mut c_info = info(format, colorspace, range);
    let mut r_info = c_info;
    // SAFETY: the fixture mixes are live; the infos are live and laid out
    // as the C's (checked by `layout_matches_c`).
    unsafe {
        oracle_vmi_reset();
        oracle_set_video_matrix(oracle_vmi_mix(0), &mut c_info);
        rust(oracle_vmi_mix(1), &mut r_info);
    }
    assert_eq!(
        matrix(1),
        matrix(0),
        "format {format} colorspace {colorspace} range {range}"
    );
    // SAFETY: plain fixture queries.
    unsafe {
        assert!(oracle_vmi_untouched(0));
        assert!(oracle_vmi_untouched(1), "only color_matrix is written");
    }
    assert_eq!(fields(&r_info), fields(&c_info), "the info is only read");
    assert_eq!(r_info.name, c_info.name);
}

unsafe fn shim(video: *mut Mix, info: *mut OutputInfo) {
    // SAFETY: forwarded.
    unsafe { set_video_matrix(video, info) }
}

unsafe fn shim_body(video: *mut Mix, info: *mut OutputInfo) {
    // SAFETY: forwarded; `Libobs` is the real adapter.
    unsafe { set_video_matrix_with(&mut Libobs, video, info) }
}

#[test]
fn layout_matches_c() {
    let mut c = [0usize; 32];
    // SAFETY: 32 writable words.
    let n = unsafe { oracle_vmi_layout(c.as_mut_ptr(), c.len()) };
    let rust = [
        size_of::<OutputInfo>(),
        offset_of!(OutputInfo, name),
        offset_of!(OutputInfo, format),
        offset_of!(OutputInfo, fps_num),
        offset_of!(OutputInfo, fps_den),
        offset_of!(OutputInfo, width),
        offset_of!(OutputInfo, height),
        offset_of!(OutputInfo, cache_size),
        offset_of!(OutputInfo, colorspace),
        offset_of!(OutputInfo, range),
        size_of::<obs_video_info>(),
        offset_of!(obs_video_info, graphics_module),
        offset_of!(obs_video_info, fps_num),
        offset_of!(obs_video_info, fps_den),
        offset_of!(obs_video_info, base_width),
        offset_of!(obs_video_info, base_height),
        offset_of!(obs_video_info, output_width),
        offset_of!(obs_video_info, output_height),
        offset_of!(obs_video_info, output_format),
        offset_of!(obs_video_info, adapter),
        offset_of!(obs_video_info, gpu_conversion),
        offset_of!(obs_video_info, colorspace),
        offset_of!(obs_video_info, range),
        offset_of!(obs_video_info, scale_type),
    ];
    assert_eq!(&c[..n], &rust[..]);
}

#[test]
fn every_format_colorspace_and_range_matches_c() {
    for format in FORMATS {
        for colorspace in COLORSPACES {
            for range in RANGES {
                check_matrix(format, colorspace, range, shim);
                check_matrix(format, colorspace, range, shim_body);
            }
        }
    }
}

fn check_info(ovi: obs_video_info, prefill: OutputInfo) {
    let (mut c_vi, mut r_vi) = (prefill, prefill);
    let (mut c_ovi, mut r_ovi) = (ovi, ovi);
    // SAFETY: live, correctly laid out structs.
    unsafe {
        oracle_make_video_info(&mut c_vi, &mut c_ovi);
        make_video_info(&mut r_vi, &mut r_ovi);
    }
    // SAFETY: both store a static C string.
    let (c_name, r_name) = unsafe { (CStr::from_ptr(c_vi.name), CStr::from_ptr(r_vi.name)) };
    assert_eq!(r_name, c_name);
    assert_eq!(fields(&r_vi), fields(&c_vi));
    assert_eq!((r_ovi, c_ovi), (ovi, ovi), "the video info is only read");
}

#[allow(clippy::too_many_arguments)]
fn ovi(
    fps: (u32, u32),
    base: (u32, u32),
    output: (u32, u32),
    format: c_int,
    adapter: u32,
    gpu_conversion: bool,
    colorspace: c_int,
    range: c_int,
    scale_type: c_int,
) -> obs_video_info {
    obs_video_info {
        graphics_module: c"libobs-opengl".as_ptr(),
        fps_num: fps.0,
        fps_den: fps.1,
        base_width: base.0,
        base_height: base.1,
        output_width: output.0,
        output_height: output.1,
        output_format: format,
        adapter,
        gpu_conversion,
        colorspace,
        range,
        scale_type,
    }
}

fn prefill(name: *const c_char, fill: u32, cache_size: usize) -> OutputInfo {
    OutputInfo {
        name,
        format: fill as c_int,
        fps_num: fill,
        fps_den: fill,
        width: fill,
        height: fill,
        cache_size,
        colorspace: fill as c_int,
        range: fill as c_int,
    }
}

#[test]
fn make_video_info_matches_c_at_the_edges() {
    for &format in &[-1, 0, 2, 25, 26, c_int::MAX] {
        for &(num, den) in &[(0, 0), (30, 1), (60000, 1001), (u32::MAX, u32::MAX)] {
            for &(w, h) in &[(0, 0), (1920, 1080), (u32::MAX, 1)] {
                let v = ovi((num, den), (w, h), (h, w), format, 0, false, 2, 1, 3);
                check_info(v, prefill(ptr::null(), 0, 0));
                check_info(v, prefill(c"stale".as_ptr(), 0xa5a5_a5a5, usize::MAX));
            }
        }
    }
}

proptest! {
    #[test]
    fn arbitrary_video_info_matches_c(
        fps in any::<(u32, u32)>(),
        base in any::<(u32, u32)>(),
        output in any::<(u32, u32)>(),
        format in any::<c_int>(),
        adapter in any::<u32>(),
        gpu_conversion in any::<bool>(),
        colorspace in any::<c_int>(),
        range in any::<c_int>(),
        scale_type in any::<c_int>(),
        fill in any::<u32>(),
        cache_size in any::<usize>(),
    ) {
        let v = ovi(fps, base, output, format, adapter, gpu_conversion, colorspace, range, scale_type);
        check_info(v, prefill(c"stale".as_ptr(), fill, cache_size));
    }

    #[test]
    fn arbitrary_matrix_inputs_match_c(
        format in -4..40 as c_int,
        colorspace in COLORSPACES,
        range in -4..8 as c_int,
    ) {
        check_matrix(format, colorspace, range, shim);
    }
}
