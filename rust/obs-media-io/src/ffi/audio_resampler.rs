//! Original resampler C ABI and FFmpeg kernel boundary. No FFmpeg structure
//! layout is assumed by Rust; version-dependent layout allocation stays in C.
use super::audio_io::{get_audio_planes, get_audio_size, resample_info};
use crate::audio_convert::{self, DirectOp};
use crate::audio_io::audio_format_from_c;
use crate::audio_resampler::{Event, Host, Info, Resampler};
use crate::audio_resampler_drift;
use core::{ffi::c_void, ptr, slice};

unsafe extern "C" {
    fn obs_audio_resampler_alloc(
        dst: *const resample_info,
        src: *const resample_info,
    ) -> *mut c_void;
    fn obs_audio_resampler_log(kind: i32, code: i32, input: u64, output: u64, rate: f64);
    fn swr_set_matrix(context: *mut c_void, matrix: *const f64, stride: i32) -> i32;
    fn swr_init(context: *mut c_void) -> i32;
    fn swr_set_compensation(context: *mut c_void, delta: i32, distance: i32) -> i32;
    fn swr_get_delay(context: *mut c_void, base: i64) -> i64;
    fn av_rescale_rnd(value: i64, numerator: i64, denominator: i64, round: i32) -> i64;
    fn av_samples_alloc(
        planes: *mut *mut u8,
        linesize: *mut i32,
        channels: i32,
        samples: i32,
        format: i32,
        align: i32,
    ) -> i32;
    fn av_freep(ptr: *mut c_void);
    fn swr_free(context: *mut *mut c_void);
    fn swr_convert(
        context: *mut c_void,
        output: *mut *mut u8,
        capacity: i32,
        input: *const *const u8,
        frames: i32,
    ) -> i32;
}

fn description(info: Info) -> resample_info {
    resample_info {
        samples_per_sec: info.rate,
        format: info.format,
        speakers: info.speakers,
    }
}
fn info(raw: resample_info) -> Info {
    Info {
        rate: raw.samples_per_sec,
        format: raw.format,
        speakers: raw.speakers,
    }
}

struct Adapter {
    context: *mut c_void,
    output: [*mut u8; 8],
    /// Output plane count and bytes per frame in each output plane (#6571).
    planes: usize,
    frame_bytes: usize,
    /// Input plane count and bytes per frame in each input plane (#6571).
    src_planes: usize,
    src_frame_bytes: usize,
    /// Channel count and selected direct conversion kernel, if any (#6571).
    channels: usize,
    direct_op: Option<DirectOp>,
    #[cfg(target_arch = "x86_64")]
    avx2_fn: Option<avx2::KernelFn>,
}

impl Adapter {
    fn new() -> Self {
        Self {
            context: ptr::null_mut(),
            output: [ptr::null_mut(); 8],
            planes: 0,
            frame_bytes: 0,
            src_planes: 0,
            src_frame_bytes: 0,
            channels: 0,
            direct_op: None,
            #[cfg(target_arch = "x86_64")]
            avx2_fn: None,
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod avx2 {
    use crate::audio_convert::{DirectOp, S16_SCALE, S32_SCALE, U8_SCALE};
    use core::arch::x86_64::{
        __m256, _mm_loadl_epi64, _mm_loadu_si128, _mm256_castps_si256, _mm256_cvtepi16_epi32,
        _mm256_cvtepi32_ps, _mm256_cvtepu8_epi32, _mm256_loadu_ps, _mm256_loadu_si256,
        _mm256_mul_ps, _mm256_permute2f128_ps, _mm256_permute4x64_epi64, _mm256_set1_ps,
        _mm256_shuffle_ps, _mm256_slli_epi32, _mm256_srai_epi32, _mm256_storeu_ps,
        _mm256_storeu_si256, _mm256_sub_ps, _mm256_unpackhi_ps, _mm256_unpacklo_ps,
    };

    /// Pre-selected AVX2 prefix kernel: processes `frames & !7` frames directly
    /// from validated input/output plane pointer arrays.
    pub(super) type KernelFn = unsafe fn(*const *const u8, *const *mut u8, usize, usize, usize);

    pub(super) fn select(op: DirectOp, channels: usize, src_planes: usize) -> Option<KernelFn> {
        if !std::is_x86_feature_detected!("avx2") {
            return None;
        }
        let f: KernelFn = match (op, channels, src_planes) {
            (DirectOp::S16ToFloat, _, _) => run_s16_to_f32_contiguous,
            (DirectOp::S32ToFloat, _, _) => run_s32_to_f32_contiguous,
            (DirectOp::U8ToFloat, _, _) => run_u8_to_f32_contiguous,
            (DirectOp::S16ToFloatPlanar, 2, _) => run_s16_stereo_to_f32p,
            (DirectOp::S16ToFloatPlanar, 8, _) => run_s16_8ch_to_f32p,
            (DirectOp::S32ToFloatPlanar, 2, _) => run_s32_stereo_to_f32p,
            (DirectOp::S32ToFloatPlanar, 8, _) => run_s32_8ch_to_f32p,
            (DirectOp::FloatToFloatPlanar | DirectOp::S32ToS32Planar, 2, _) => {
                run_deinterleave_u32_stereo
            }
            (DirectOp::FloatToFloatPlanar | DirectOp::S32ToS32Planar, 8, _) => {
                run_deinterleave_u32_8ch
            }
            (DirectOp::FloatPlanarToFloat | DirectOp::S32PlanarToS32, 2, _) => {
                run_interleave_u32_stereo
            }
            (DirectOp::FloatPlanarToFloat | DirectOp::S32PlanarToS32, 8, _) => {
                run_interleave_u32_8ch
            }
            _ => return None,
        };
        Some(f)
    }

    #[inline]
    #[target_feature(enable = "avx2")]
    unsafe fn transpose_8x8(r: &mut [__m256; 8]) {
        let t0 = _mm256_unpacklo_ps(r[0], r[1]);
        let t1 = _mm256_unpackhi_ps(r[0], r[1]);
        let t2 = _mm256_unpacklo_ps(r[2], r[3]);
        let t3 = _mm256_unpackhi_ps(r[2], r[3]);
        let t4 = _mm256_unpacklo_ps(r[4], r[5]);
        let t5 = _mm256_unpackhi_ps(r[4], r[5]);
        let t6 = _mm256_unpacklo_ps(r[6], r[7]);
        let t7 = _mm256_unpackhi_ps(r[6], r[7]);

        let s0 = _mm256_shuffle_ps::<0x44>(t0, t2);
        let s1 = _mm256_shuffle_ps::<0xEE>(t0, t2);
        let s2 = _mm256_shuffle_ps::<0x44>(t1, t3);
        let s3 = _mm256_shuffle_ps::<0xEE>(t1, t3);
        let s4 = _mm256_shuffle_ps::<0x44>(t4, t6);
        let s5 = _mm256_shuffle_ps::<0xEE>(t4, t6);
        let s6 = _mm256_shuffle_ps::<0x44>(t5, t7);
        let s7 = _mm256_shuffle_ps::<0xEE>(t5, t7);

        r[0] = _mm256_permute2f128_ps::<0x20>(s0, s4);
        r[1] = _mm256_permute2f128_ps::<0x20>(s1, s5);
        r[2] = _mm256_permute2f128_ps::<0x20>(s2, s6);
        r[3] = _mm256_permute2f128_ps::<0x20>(s3, s7);
        r[4] = _mm256_permute2f128_ps::<0x31>(s0, s4);
        r[5] = _mm256_permute2f128_ps::<0x31>(s1, s5);
        r[6] = _mm256_permute2f128_ps::<0x31>(s2, s6);
        r[7] = _mm256_permute2f128_ps::<0x31>(s3, s7);
    }

    #[target_feature(enable = "avx2")]
    unsafe fn run_s16_to_f32_contiguous(
        src_planes: *const *const u8,
        dst_planes: *const *mut u8,
        vec_frames: usize,
        channels: usize,
        plane_count: usize,
    ) {
        let count = if plane_count == 1 {
            vec_frames * channels
        } else {
            vec_frames
        };
        let scale = _mm256_set1_ps(S16_SCALE);
        for p in 0..plane_count {
            // SAFETY: caller validated `plane_count` non-null planes sized for `count` samples.
            unsafe {
                let src = *src_planes.add(p);
                let dst = *dst_planes.add(p);
                let mut i = 0;
                while i + 16 <= count {
                    let a = _mm_loadu_si128(src.add(i * 2).cast());
                    let b = _mm_loadu_si128(src.add((i + 8) * 2).cast());
                    let fa = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_cvtepi16_epi32(a)), scale);
                    let fb = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_cvtepi16_epi32(b)), scale);
                    _mm256_storeu_ps(dst.add(i * 4).cast(), fa);
                    _mm256_storeu_ps(dst.add((i + 8) * 4).cast(), fb);
                    i += 16;
                }
                while i + 8 <= count {
                    let a = _mm_loadu_si128(src.add(i * 2).cast());
                    let fa = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_cvtepi16_epi32(a)), scale);
                    _mm256_storeu_ps(dst.add(i * 4).cast(), fa);
                    i += 8;
                }
            }
        }
    }

    #[target_feature(enable = "avx2")]
    unsafe fn run_s32_to_f32_contiguous(
        src_planes: *const *const u8,
        dst_planes: *const *mut u8,
        vec_frames: usize,
        channels: usize,
        plane_count: usize,
    ) {
        let count = if plane_count == 1 {
            vec_frames * channels
        } else {
            vec_frames
        };
        let scale = _mm256_set1_ps(S32_SCALE);
        for p in 0..plane_count {
            // SAFETY: caller validated `plane_count` non-null planes sized for `count` samples.
            unsafe {
                let src = *src_planes.add(p);
                let dst = *dst_planes.add(p);
                let mut i = 0;
                while i + 16 <= count {
                    let a = _mm256_loadu_si256(src.add(i * 4).cast());
                    let b = _mm256_loadu_si256(src.add((i + 8) * 4).cast());
                    let fa = _mm256_mul_ps(_mm256_cvtepi32_ps(a), scale);
                    let fb = _mm256_mul_ps(_mm256_cvtepi32_ps(b), scale);
                    _mm256_storeu_ps(dst.add(i * 4).cast(), fa);
                    _mm256_storeu_ps(dst.add((i + 8) * 4).cast(), fb);
                    i += 16;
                }
                while i + 8 <= count {
                    let a = _mm256_loadu_si256(src.add(i * 4).cast());
                    let fa = _mm256_mul_ps(_mm256_cvtepi32_ps(a), scale);
                    _mm256_storeu_ps(dst.add(i * 4).cast(), fa);
                    i += 8;
                }
            }
        }
    }

    #[target_feature(enable = "avx2")]
    unsafe fn run_u8_to_f32_contiguous(
        src_planes: *const *const u8,
        dst_planes: *const *mut u8,
        vec_frames: usize,
        channels: usize,
        plane_count: usize,
    ) {
        let count = if plane_count == 1 {
            vec_frames * channels
        } else {
            vec_frames
        };
        let bias = _mm256_set1_ps(128.0);
        let scale = _mm256_set1_ps(U8_SCALE);
        for p in 0..plane_count {
            // SAFETY: caller validated `plane_count` non-null planes sized for `count` samples.
            unsafe {
                let src = *src_planes.add(p);
                let dst = *dst_planes.add(p);
                let mut i = 0;
                while i + 8 <= count {
                    let a = _mm_loadl_epi64(src.add(i).cast());
                    let f = _mm256_mul_ps(
                        _mm256_sub_ps(_mm256_cvtepi32_ps(_mm256_cvtepu8_epi32(a)), bias),
                        scale,
                    );
                    _mm256_storeu_ps(dst.add(i * 4).cast(), f);
                    i += 8;
                }
            }
        }
    }

    #[target_feature(enable = "avx2")]
    unsafe fn run_s16_stereo_to_f32p(
        src_planes: *const *const u8,
        dst_planes: *const *mut u8,
        vec_frames: usize,
        _channels: usize,
        _plane_count: usize,
    ) {
        let scale = _mm256_set1_ps(S16_SCALE);
        // SAFETY: caller validated 1 input plane and 2 output planes sized for `vec_frames`.
        unsafe {
            let src = *src_planes;
            let dst0 = *dst_planes;
            let dst1 = *dst_planes.add(1);
            let mut i = 0;
            while i + 8 <= vec_frames {
                let v = _mm256_loadu_si256(src.add(i * 4).cast());
                let l_i32 = _mm256_srai_epi32::<16>(_mm256_slli_epi32::<16>(v));
                let r_i32 = _mm256_srai_epi32::<16>(v);
                _mm256_storeu_ps(
                    dst0.add(i * 4).cast(),
                    _mm256_mul_ps(_mm256_cvtepi32_ps(l_i32), scale),
                );
                _mm256_storeu_ps(
                    dst1.add(i * 4).cast(),
                    _mm256_mul_ps(_mm256_cvtepi32_ps(r_i32), scale),
                );
                i += 8;
            }
        }
    }

    #[target_feature(enable = "avx2")]
    unsafe fn run_s32_stereo_to_f32p(
        src_planes: *const *const u8,
        dst_planes: *const *mut u8,
        vec_frames: usize,
        _channels: usize,
        _plane_count: usize,
    ) {
        let scale = _mm256_set1_ps(S32_SCALE);
        // SAFETY: caller validated 1 input plane and 2 output planes sized for `vec_frames`.
        unsafe {
            let src = *src_planes;
            let dst0 = *dst_planes;
            let dst1 = *dst_planes.add(1);
            let mut i = 0;
            while i + 8 <= vec_frames {
                let a = _mm256_loadu_ps(src.add(i * 8).cast());
                let b = _mm256_loadu_ps(src.add(i * 8 + 32).cast());
                let l_i32 = _mm256_permute4x64_epi64::<0xD8>(_mm256_castps_si256(
                    _mm256_shuffle_ps::<0x88>(a, b),
                ));
                let r_i32 = _mm256_permute4x64_epi64::<0xD8>(_mm256_castps_si256(
                    _mm256_shuffle_ps::<0xDD>(a, b),
                ));
                _mm256_storeu_ps(
                    dst0.add(i * 4).cast(),
                    _mm256_mul_ps(_mm256_cvtepi32_ps(l_i32), scale),
                );
                _mm256_storeu_ps(
                    dst1.add(i * 4).cast(),
                    _mm256_mul_ps(_mm256_cvtepi32_ps(r_i32), scale),
                );
                i += 8;
            }
        }
    }

    #[target_feature(enable = "avx2")]
    unsafe fn run_deinterleave_u32_stereo(
        src_planes: *const *const u8,
        dst_planes: *const *mut u8,
        vec_frames: usize,
        _channels: usize,
        _plane_count: usize,
    ) {
        // SAFETY: caller validated 1 input plane and 2 output planes sized for `vec_frames`.
        unsafe {
            let src = *src_planes;
            let dst0 = *dst_planes;
            let dst1 = *dst_planes.add(1);
            let mut i = 0;
            while i + 8 <= vec_frames {
                let a = _mm256_loadu_ps(src.add(i * 8).cast());
                let b = _mm256_loadu_ps(src.add(i * 8 + 32).cast());
                let l =
                    _mm256_permute4x64_epi64::<0xD8>(_mm256_castps_si256(
                        _mm256_shuffle_ps::<0x88>(a, b),
                    ));
                let r =
                    _mm256_permute4x64_epi64::<0xD8>(_mm256_castps_si256(
                        _mm256_shuffle_ps::<0xDD>(a, b),
                    ));
                _mm256_storeu_si256(dst0.add(i * 4).cast(), l);
                _mm256_storeu_si256(dst1.add(i * 4).cast(), r);
                i += 8;
            }
        }
    }

    #[target_feature(enable = "avx2")]
    unsafe fn run_interleave_u32_stereo(
        src_planes: *const *const u8,
        dst_planes: *const *mut u8,
        vec_frames: usize,
        _channels: usize,
        _plane_count: usize,
    ) {
        // SAFETY: caller validated 2 input planes and 1 output plane sized for `vec_frames`.
        unsafe {
            let src0 = *src_planes;
            let src1 = *src_planes.add(1);
            let dst = *dst_planes;
            let mut i = 0;
            while i + 8 <= vec_frames {
                let l = _mm256_loadu_ps(src0.add(i * 4).cast());
                let r = _mm256_loadu_ps(src1.add(i * 4).cast());
                let lo = _mm256_unpacklo_ps(l, r);
                let hi = _mm256_unpackhi_ps(l, r);
                let out0 = _mm256_permute2f128_ps::<0x20>(lo, hi);
                let out1 = _mm256_permute2f128_ps::<0x31>(lo, hi);
                _mm256_storeu_ps(dst.add(i * 8).cast(), out0);
                _mm256_storeu_ps(dst.add(i * 8 + 32).cast(), out1);
                i += 8;
            }
        }
    }

    #[target_feature(enable = "avx2")]
    unsafe fn run_deinterleave_u32_8ch(
        src_planes: *const *const u8,
        dst_planes: *const *mut u8,
        vec_frames: usize,
        _channels: usize,
        _plane_count: usize,
    ) {
        // SAFETY: caller validated 1 input plane and 8 output planes sized for `vec_frames`.
        unsafe {
            let src = *src_planes;
            let dst = [
                *dst_planes,
                *dst_planes.add(1),
                *dst_planes.add(2),
                *dst_planes.add(3),
                *dst_planes.add(4),
                *dst_planes.add(5),
                *dst_planes.add(6),
                *dst_planes.add(7),
            ];
            let mut i = 0;
            while i + 8 <= vec_frames {
                let base = src.add(i * 32);
                let mut rows = [
                    _mm256_loadu_ps(base.cast()),
                    _mm256_loadu_ps(base.add(32).cast()),
                    _mm256_loadu_ps(base.add(64).cast()),
                    _mm256_loadu_ps(base.add(96).cast()),
                    _mm256_loadu_ps(base.add(128).cast()),
                    _mm256_loadu_ps(base.add(160).cast()),
                    _mm256_loadu_ps(base.add(192).cast()),
                    _mm256_loadu_ps(base.add(224).cast()),
                ];
                transpose_8x8(&mut rows);
                for (ch, row) in rows.into_iter().enumerate() {
                    _mm256_storeu_ps(dst[ch].add(i * 4).cast(), row);
                }
                i += 8;
            }
        }
    }

    #[target_feature(enable = "avx2")]
    unsafe fn run_interleave_u32_8ch(
        src_planes: *const *const u8,
        dst_planes: *const *mut u8,
        vec_frames: usize,
        _channels: usize,
        _plane_count: usize,
    ) {
        // SAFETY: caller validated 8 input planes and 1 output plane sized for `vec_frames`.
        unsafe {
            let src = [
                *src_planes,
                *src_planes.add(1),
                *src_planes.add(2),
                *src_planes.add(3),
                *src_planes.add(4),
                *src_planes.add(5),
                *src_planes.add(6),
                *src_planes.add(7),
            ];
            let dst = *dst_planes;
            let mut i = 0;
            while i + 8 <= vec_frames {
                let mut rows = [
                    _mm256_loadu_ps(src[0].add(i * 4).cast()),
                    _mm256_loadu_ps(src[1].add(i * 4).cast()),
                    _mm256_loadu_ps(src[2].add(i * 4).cast()),
                    _mm256_loadu_ps(src[3].add(i * 4).cast()),
                    _mm256_loadu_ps(src[4].add(i * 4).cast()),
                    _mm256_loadu_ps(src[5].add(i * 4).cast()),
                    _mm256_loadu_ps(src[6].add(i * 4).cast()),
                    _mm256_loadu_ps(src[7].add(i * 4).cast()),
                ];
                transpose_8x8(&mut rows);
                let base = dst.add(i * 32);
                for (f, row) in rows.into_iter().enumerate() {
                    _mm256_storeu_ps(base.add(f * 32).cast(), row);
                }
                i += 8;
            }
        }
    }

    #[target_feature(enable = "avx2")]
    unsafe fn run_s16_8ch_to_f32p(
        src_planes: *const *const u8,
        dst_planes: *const *mut u8,
        vec_frames: usize,
        _channels: usize,
        _plane_count: usize,
    ) {
        let scale = _mm256_set1_ps(S16_SCALE);
        // SAFETY: caller validated 1 input plane and 8 output planes sized for `vec_frames`.
        unsafe {
            let src = *src_planes;
            let dst = [
                *dst_planes,
                *dst_planes.add(1),
                *dst_planes.add(2),
                *dst_planes.add(3),
                *dst_planes.add(4),
                *dst_planes.add(5),
                *dst_planes.add(6),
                *dst_planes.add(7),
            ];
            let mut i = 0;
            while i + 8 <= vec_frames {
                let base = src.add(i * 16);
                let mut rows = [_mm256_set1_ps(0.0); 8];
                for (f, slot) in rows.iter_mut().enumerate() {
                    let v = _mm_loadu_si128(base.add(f * 16).cast());
                    *slot = _mm256_mul_ps(_mm256_cvtepi32_ps(_mm256_cvtepi16_epi32(v)), scale);
                }
                transpose_8x8(&mut rows);
                for (ch, row) in rows.into_iter().enumerate() {
                    _mm256_storeu_ps(dst[ch].add(i * 4).cast(), row);
                }
                i += 8;
            }
        }
    }

    #[target_feature(enable = "avx2")]
    unsafe fn run_s32_8ch_to_f32p(
        src_planes: *const *const u8,
        dst_planes: *const *mut u8,
        vec_frames: usize,
        _channels: usize,
        _plane_count: usize,
    ) {
        let scale = _mm256_set1_ps(S32_SCALE);
        // SAFETY: caller validated 1 input plane and 8 output planes sized for `vec_frames`.
        unsafe {
            let src = *src_planes;
            let dst = [
                *dst_planes,
                *dst_planes.add(1),
                *dst_planes.add(2),
                *dst_planes.add(3),
                *dst_planes.add(4),
                *dst_planes.add(5),
                *dst_planes.add(6),
                *dst_planes.add(7),
            ];
            let mut i = 0;
            while i + 8 <= vec_frames {
                let base = src.add(i * 32);
                let mut rows = [_mm256_set1_ps(0.0); 8];
                for (f, slot) in rows.iter_mut().enumerate() {
                    let v = _mm256_loadu_si256(base.add(f * 32).cast());
                    *slot = _mm256_mul_ps(_mm256_cvtepi32_ps(v), scale);
                }
                transpose_8x8(&mut rows);
                for (ch, row) in rows.into_iter().enumerate() {
                    _mm256_storeu_ps(dst[ch].add(i * 4).cast(), row);
                }
                i += 8;
            }
        }
    }
}
// The private input token can only be constructed by the unsafe C entry point.
struct Input(*const *const u8);
impl Host for Adapter {
    type Input = Input;
    fn alloc(&mut self, dst: Info, src: Info) -> bool {
        self.planes = get_audio_planes(dst.format, dst.speakers);
        self.frame_bytes = get_audio_size(dst.format, dst.speakers, 1);
        self.src_planes = get_audio_planes(src.format, src.speakers);
        self.src_frame_bytes = get_audio_size(src.format, src.speakers, 1);
        let channels = audio_resampler_drift::output_channels(dst.speakers);
        self.channels = usize::try_from(channels).unwrap_or(0);
        self.direct_op = if dst.rate == src.rate && dst.speakers == src.speakers {
            audio_format_from_c(src.format)
                .zip(audio_format_from_c(dst.format))
                .and_then(|(s, d)| audio_convert::direct_op(s, d, channels))
        } else {
            None
        };
        #[cfg(target_arch = "x86_64")]
        {
            self.avx2_fn = self
                .direct_op
                .and_then(|op| avx2::select(op, self.channels, self.src_planes));
        }
        // SAFETY: stack descriptions live through the call; C retains neither.
        self.context = unsafe { obs_audio_resampler_alloc(&description(dst), &description(src)) };
        !self.context.is_null()
    }
    fn matrix(&mut self, row: &[f64; 8]) -> i32 {
        // SAFETY: initialized context and a complete eight-channel row.
        unsafe { swr_set_matrix(self.context, row.as_ptr(), 1) }
    }
    fn init(&mut self) -> i32 {
        // SAFETY: alloc succeeded.
        unsafe { swr_init(self.context) }
    }
    fn compensate(&mut self, delta: i32, distance: i32) -> i32 {
        // SAFETY: owned initialized context.
        unsafe { swr_set_compensation(self.context, delta, distance) }
    }
    fn delay(&mut self, base: i64) -> i64 {
        // SAFETY: owned initialized context; bases are the input rate or 1e9.
        unsafe { swr_get_delay(self.context, base) }
    }
    fn rescale(&mut self, value: i64, n: i64, d: i64) -> i64 {
        // SAFETY: FFmpeg integer helper; swr_init rejected invalid rates.
        unsafe { av_rescale_rnd(value, n, d, 3) }
    }
    fn resize(&mut self, channels: u32, frames: i32, format: i32) {
        // SAFETY: FFmpeg allocated plane zero; av_freep accepts NULL. The
        // allocation fills at most eight pointers, with the original alignment.
        unsafe {
            av_freep(ptr::from_mut(&mut self.output[0]).cast());
            av_samples_alloc(
                self.output.as_mut_ptr(),
                ptr::null_mut(),
                channels.cast_signed(),
                frames,
                format,
                0,
            );
        }
    }
    fn convert(&mut self, capacity: i32, input: Input, frames: i32) -> i32 {
        // SAFETY: Input is private and comes only from the C caller's valid
        // input planes. Output belongs to this adapter and has capacity frames.
        unsafe {
            swr_convert(
                self.context,
                self.output.as_mut_ptr(),
                capacity,
                input.0,
                frames,
            )
        }
    }
    fn copy(&mut self, input: &Input, frames: i32) -> bool {
        let Ok(frames) = usize::try_from(frames) else {
            return false;
        };
        let Some(bytes) = frames.checked_mul(self.frame_bytes) else {
            return false;
        };
        let planes = &self.output[..self.planes.min(self.output.len())];
        if planes.is_empty() || planes.iter().any(|plane| plane.is_null()) {
            return false;
        }
        for (index, &plane) in planes.iter().enumerate() {
            // SAFETY: the input has the output's format and layout, so the
            // caller of audio_resampler_resample() passes this many planes of
            // at least `frames` frames each; resize() made every output plane
            // hold at least `frames` frames; the two never overlap.
            unsafe { ptr::copy_nonoverlapping(*input.0.add(index), plane, bytes) };
        }
        true
    }
    fn convert_direct(&mut self, input: &Input, frames: i32) -> bool {
        let Some(op) = self.direct_op else {
            return false;
        };
        let Ok(frames) = usize::try_from(frames) else {
            return false;
        };
        let dst_count = self.planes.min(self.output.len());
        let src_count = self.src_planes.min(self.output.len());
        if dst_count == 0 || src_count == 0 || self.output[..dst_count].iter().any(|p| p.is_null())
        {
            return false;
        }
        if frames == 0 {
            return true;
        }
        if input.0.is_null() {
            return false;
        }
        if frames.checked_mul(self.src_frame_bytes).is_none()
            || frames.checked_mul(self.frame_bytes).is_none()
        {
            return false;
        }
        for idx in 0..src_count {
            // SAFETY: caller supplies `src_count` readable plane pointers.
            if unsafe { (*input.0.add(idx)).is_null() } {
                return false;
            }
        }
        if op == DirectOp::Copy {
            let dst_bytes = frames * self.frame_bytes;
            for (idx, &dst) in self.output[..dst_count].iter().enumerate() {
                // SAFETY: same plane byte size, non-null and non-overlapping.
                unsafe { ptr::copy_nonoverlapping(*input.0.add(idx), dst, dst_bytes) };
            }
            return true;
        }
        #[cfg(target_arch = "x86_64")]
        let done = if frames >= 8
            && let Some(kernel) = self.avx2_fn
        {
            let vec_frames = frames & !7;
            // SAFETY: `kernel` was selected after `is_x86_feature_detected!("avx2")`,
            // and all `src_count`/`dst_count` plane pointers were validated non-null.
            unsafe {
                kernel(
                    input.0,
                    self.output.as_ptr(),
                    vec_frames,
                    self.channels,
                    dst_count,
                );
            }
            if vec_frames == frames {
                return true;
            }
            vec_frames
        } else {
            0
        };
        #[cfg(not(target_arch = "x86_64"))]
        let done = 0usize;
        let rem = frames - done;
        let src_off = done * self.src_frame_bytes;
        let dst_off = done * self.frame_bytes;
        let rem_src_bytes = rem * self.src_frame_bytes;
        let rem_dst_bytes = rem * self.frame_bytes;
        let mut in_slices: [&[u8]; 8] = [&[]; 8];
        for (idx, slot) in in_slices.iter_mut().take(src_count).enumerate() {
            // SAFETY: validated non-null plane with `src_off + rem_src_bytes` bytes.
            *slot =
                unsafe { slice::from_raw_parts((*input.0.add(idx)).add(src_off), rem_src_bytes) };
        }
        let mut out_slices: [&mut [u8]; 8] = Default::default();
        for (idx, slot) in out_slices.iter_mut().take(dst_count).enumerate() {
            // SAFETY: validated non-null owned output plane with `dst_off + rem_dst_bytes` bytes.
            *slot =
                unsafe { slice::from_raw_parts_mut(self.output[idx].add(dst_off), rem_dst_bytes) };
        }
        audio_convert::convert_direct(
            op,
            self.channels,
            rem,
            &in_slices[..src_count],
            &mut out_slices[..dst_count],
        );
        true
    }
    fn log(&mut self, event: Event) {
        let (kind, code, input, output, rate) = match event {
            Event::Allocation => (0, 0, 0, 0, 0.0),
            Event::Matrix => (1, 0, 0, 0, 0.0),
            Event::Init(e) => (2, e, 0, 0, 0.0),
            Event::Engage => (3, 0, 0, 0, 0.0),
            Event::Compensation(e) => (4, e, 0, 0, 0.0),
            Event::Convert(e) => (5, e, 0, 0, 0.0),
            Event::Drift(i, o, r) => (6, 0, i, o, r),
        };
        // SAFETY: scalar arguments; formatting and log levels stay in C.
        unsafe { obs_audio_resampler_log(kind, code, input, output, rate) };
    }
}
impl Drop for Adapter {
    fn drop(&mut self) {
        // SAFETY: both resources are exclusively owned here. FFmpeg accepts
        // NULL after failed/partial initialization.
        unsafe {
            swr_free(&mut self.context);
            av_freep(ptr::from_mut(&mut self.output[0]).cast());
        }
    }
}

/// Opaque resampler handle. Only the four public functions access its storage.
pub struct AudioResampler(Resampler<Adapter>);

/// # Safety
/// Both descriptions must point to initialized resample_info objects.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_resampler_create(
    dst: *const resample_info,
    src: *const resample_info,
) -> *mut AudioResampler {
    // SAFETY: caller supplies live descriptions. NULL is rejected defensively.
    let (Some(dst), Some(src)) = (unsafe { dst.as_ref() }, unsafe { src.as_ref() }) else {
        return ptr::null_mut();
    };
    Resampler::create(Adapter::new(), info(*dst), info(*src)).map_or(ptr::null_mut(), |rs| {
        Box::into_raw(Box::new(AudioResampler(rs)))
    })
}
/// # Safety
/// Handle is NULL or created here, exclusively owned, and never used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_resampler_destroy(rs: *mut AudioResampler) {
    if !rs.is_null() {
        // SAFETY: balances Box::into_raw in create.
        drop(unsafe { Box::from_raw(rs) });
    }
}
/// # Safety
/// Handle is NULL or live and exclusively borrowed for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_resampler_set_compensation_error(
    rs: *mut AudioResampler,
    error_ns: i64,
) {
    // SAFETY: caller supplies the handle; NULL is explicitly allowed.
    if let Some(rs) = unsafe { rs.as_mut() } {
        rs.0.set_error(error_ns)
    }
}
/// # Safety
/// For a non-NULL live, exclusively borrowed handle, input contains the
/// configured planes with in_frames samples. Output has room for the configured
/// output planes; out_frames and ts_offset are writable. Output samples remain
/// valid until the next resample or destroy call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn audio_resampler_resample(
    rs: *mut AudioResampler,
    output: *mut *mut u8,
    out_frames: *mut u32,
    ts_offset: *mut u64,
    input: *const *const u8,
    in_frames: u32,
) -> bool {
    // SAFETY: caller's handle, with the original NULL early return contract.
    let Some(rs) = (unsafe { rs.as_mut() }) else {
        return false;
    };
    // SAFETY: writable timestamp; input validity is required by this entry point.
    let result =
        rs.0.resample(Input(input), in_frames, unsafe { &mut *ts_offset });
    let Some(frames) = result else { return false };
    // SAFETY: output has the configured plane count. Extra slots stay untouched.
    unsafe {
        ptr::copy_nonoverlapping(
            rs.0.host.output.as_ptr(),
            output,
            usize::try_from(rs.0.planes).unwrap_or(0),
        );
        *out_frames = frames;
    }
    true
}

/// Checked byte-plane frontend for safe-core characterization tests. It drives
/// the very same host and core as the ABI, without exposing a raw input token.
#[cfg(test)]
pub(crate) struct CheckedResampler {
    core: Resampler<Adapter>,
    src: Info,
    dst: Info,
}
#[cfg(test)]
impl CheckedResampler {
    pub(crate) fn create(dst: Info, src: Info) -> Option<Self> {
        if !valid_info(src) || !valid_info(dst) {
            return None;
        }
        Some(Self {
            core: Resampler::create(Adapter::new(), dst, src)?,
            src,
            dst,
        })
    }
    pub(crate) fn set_error(&mut self, error: i64) {
        self.core.set_error(error);
    }
    pub(crate) fn resample(
        &mut self,
        input: &[Vec<u8>],
        frames: u32,
    ) -> Option<(u32, u64, Vec<Vec<u8>>)> {
        let (planes, stride) = shape(self.src);
        let bytes = usize::try_from(frames).ok()?.checked_mul(stride)?;
        if input.len() != planes || input.iter().any(|p| p.len() < bytes) {
            return None;
        }
        let mut raw = [ptr::null(); 8];
        for (slot, data) in raw.iter_mut().zip(input) {
            *slot = data.as_ptr();
        }
        let mut offset = u64::MAX;
        let count = self
            .core
            .resample(Input(raw.as_ptr()), frames, &mut offset)?;
        let (planes, stride) = shape(self.dst);
        let bytes = usize::try_from(count).ok()?.checked_mul(stride)?;
        let mut result = Vec::new();
        for &plane in self.core.host.output.iter().take(planes) {
            if bytes == 0 {
                result.push(Vec::new());
                continue;
            }
            // SAFETY: FFmpeg returned count frames in its own output allocation,
            // and the format/plane dimensions were checked before construction.
            result.push(unsafe { core::slice::from_raw_parts(plane, bytes) }.to_vec());
        }
        Some((count, offset, result))
    }
}
#[cfg(test)]
fn valid_info(info: Info) -> bool {
    (0..=8).contains(&info.format)
        && crate::audio_resampler_drift::output_channels(info.speakers) > 0
}
#[cfg(test)]
fn shape(info: Info) -> (usize, usize) {
    let channels =
        usize::try_from(crate::audio_resampler_drift::output_channels(info.speakers)).unwrap_or(0);
    let planar = crate::audio_resampler_drift::planar_output(info.format);
    let width = match info.format {
        1 | 5 => 1,
        0 | 2 | 6 => 2,
        _ => 4,
    };
    (
        if planar { channels } else { 1 },
        width * if planar { 1 } else { channels },
    )
}

#[cfg(test)]
pub(crate) unsafe fn snapshot(
    rs: *mut AudioResampler,
) -> crate::audio_resampler_drift::Compensation {
    // SAFETY: test caller holds the live exclusive handle.
    unsafe { (*rs).0.compensation }
}
