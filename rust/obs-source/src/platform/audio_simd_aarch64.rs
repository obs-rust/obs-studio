//! AArch64 4-wide NEON audio DSP kernels for `obs-source::volume_mul` and
//! `obs-source::audio_input` (#6559, #6576).
//!
//! NEON is mandatory on every AArch64 target (Apple Silicon, ARM64 Linux,
//! ARM64 Windows), so all 4-wide (4x unrolled = 16 floats/iter) kernels run
//! unconditionally with exact scalar tails and bit-exact IEEE-754 parity.

use core::arch::aarch64::{vaddq_f32, vdupq_n_f32, vld1q_f32, vmulq_f32, vst1q_f32};

pub(crate) fn audio_simd_lanes() -> usize {
    4
}

pub(crate) fn mul_block(out: &mut [f32], vol: f32) {
    let mut ptr = out.as_mut_ptr();
    let mut rem = out.len();

    // SAFETY: NEON is baseline on AArch64; every pointer offset stays within `out`.
    unsafe {
        let v = vdupq_n_f32(vol);
        while rem >= 16 {
            let a0 = vld1q_f32(ptr);
            let a1 = vld1q_f32(ptr.add(4));
            let a2 = vld1q_f32(ptr.add(8));
            let a3 = vld1q_f32(ptr.add(12));
            vst1q_f32(ptr, vmulq_f32(a0, v));
            vst1q_f32(ptr.add(4), vmulq_f32(a1, v));
            vst1q_f32(ptr.add(8), vmulq_f32(a2, v));
            vst1q_f32(ptr.add(12), vmulq_f32(a3, v));
            ptr = ptr.add(16);
            rem -= 16;
        }
        while rem >= 4 {
            let a = vld1q_f32(ptr);
            vst1q_f32(ptr, vmulq_f32(a, v));
            ptr = ptr.add(4);
            rem -= 4;
        }
        while rem > 0 {
            *ptr *= vol;
            ptr = ptr.add(1);
            rem -= 1;
        }
    }
}

pub(crate) fn mul_data(out: &mut [f32], vol: &[f32]) {
    let mut rem = out.len().min(vol.len());
    let mut op = out.as_mut_ptr();
    let mut vp = vol.as_ptr();

    // SAFETY: NEON is baseline on AArch64; `rem` is bounded by both slice lengths.
    unsafe {
        while rem >= 16 {
            let a0 = vld1q_f32(op);
            let a1 = vld1q_f32(op.add(4));
            let a2 = vld1q_f32(op.add(8));
            let a3 = vld1q_f32(op.add(12));
            let v0 = vld1q_f32(vp);
            let v1 = vld1q_f32(vp.add(4));
            let v2 = vld1q_f32(vp.add(8));
            let v3 = vld1q_f32(vp.add(12));
            vst1q_f32(op, vmulq_f32(a0, v0));
            vst1q_f32(op.add(4), vmulq_f32(a1, v1));
            vst1q_f32(op.add(8), vmulq_f32(a2, v2));
            vst1q_f32(op.add(12), vmulq_f32(a3, v3));
            op = op.add(16);
            vp = vp.add(16);
            rem -= 16;
        }
        while rem >= 4 {
            let a = vld1q_f32(op);
            let v = vld1q_f32(vp);
            vst1q_f32(op, vmulq_f32(a, v));
            op = op.add(4);
            vp = vp.add(4);
            rem -= 4;
        }
        while rem > 0 {
            *op *= *vp;
            op = op.add(1);
            vp = vp.add(1);
            rem -= 1;
        }
    }
}

pub(crate) fn scale_stereo(left: &mut [f32], left_gain: f32, right: &mut [f32], right_gain: f32) {
    mul_block(left, left_gain);
    mul_block(right, right_gain);
}

pub(crate) fn add_plane(first: &mut [f32], other: &[f32]) {
    let mut rem = first.len().min(other.len());
    let mut fp = first.as_mut_ptr();
    let mut op = other.as_ptr();

    // SAFETY: NEON is baseline on AArch64; `rem` is bounded by both slice lengths.
    unsafe {
        while rem >= 16 {
            let a0 = vld1q_f32(fp);
            let a1 = vld1q_f32(fp.add(4));
            let a2 = vld1q_f32(fp.add(8));
            let a3 = vld1q_f32(fp.add(12));
            let b0 = vld1q_f32(op);
            let b1 = vld1q_f32(op.add(4));
            let b2 = vld1q_f32(op.add(8));
            let b3 = vld1q_f32(op.add(12));
            vst1q_f32(fp, vaddq_f32(a0, b0));
            vst1q_f32(fp.add(4), vaddq_f32(a1, b1));
            vst1q_f32(fp.add(8), vaddq_f32(a2, b2));
            vst1q_f32(fp.add(12), vaddq_f32(a3, b3));
            fp = fp.add(16);
            op = op.add(16);
            rem -= 16;
        }
        while rem >= 4 {
            let a = vld1q_f32(fp);
            let b = vld1q_f32(op);
            vst1q_f32(fp, vaddq_f32(a, b));
            fp = fp.add(4);
            op = op.add(4);
            rem -= 4;
        }
        while rem > 0 {
            *fp += *op;
            fp = fp.add(1);
            op = op.add(1);
            rem -= 1;
        }
    }
}

pub(crate) fn downmix_equal_planes(first: &mut [f32], others: &mut [&mut [f32]], scale: f32) {
    let n = others.iter().fold(first.len(), |acc, p| acc.min(p.len()));
    let fp = first.as_mut_ptr();
    let mut off = 0usize;

    // SAFETY: NEON is baseline on AArch64; `n` is the minimum length across `first` and `others`.
    unsafe {
        let vscale = vdupq_n_f32(scale);
        while off + 16 <= n {
            let mut a0 = vld1q_f32(fp.add(off));
            let mut a1 = vld1q_f32(fp.add(off + 4));
            let mut a2 = vld1q_f32(fp.add(off + 8));
            let mut a3 = vld1q_f32(fp.add(off + 12));
            for other in others.iter() {
                let op = other.as_ptr().add(off);
                a0 = vaddq_f32(a0, vld1q_f32(op));
                a1 = vaddq_f32(a1, vld1q_f32(op.add(4)));
                a2 = vaddq_f32(a2, vld1q_f32(op.add(8)));
                a3 = vaddq_f32(a3, vld1q_f32(op.add(12)));
            }
            a0 = vmulq_f32(a0, vscale);
            a1 = vmulq_f32(a1, vscale);
            a2 = vmulq_f32(a2, vscale);
            a3 = vmulq_f32(a3, vscale);
            vst1q_f32(fp.add(off), a0);
            vst1q_f32(fp.add(off + 4), a1);
            vst1q_f32(fp.add(off + 8), a2);
            vst1q_f32(fp.add(off + 12), a3);
            for other in others.iter_mut() {
                let op = other.as_mut_ptr().add(off);
                vst1q_f32(op, a0);
                vst1q_f32(op.add(4), a1);
                vst1q_f32(op.add(8), a2);
                vst1q_f32(op.add(12), a3);
            }
            off += 16;
        }
        while off + 4 <= n {
            let mut a = vld1q_f32(fp.add(off));
            for other in others.iter() {
                a = vaddq_f32(a, vld1q_f32(other.as_ptr().add(off)));
            }
            a = vmulq_f32(a, vscale);
            vst1q_f32(fp.add(off), a);
            for other in others.iter_mut() {
                vst1q_f32(other.as_mut_ptr().add(off), a);
            }
            off += 4;
        }
        while off < n {
            let mut sum = *fp.add(off);
            for other in others.iter() {
                sum += *other.as_ptr().add(off);
            }
            let mean = sum * scale;
            *fp.add(off) = mean;
            for other in others.iter_mut() {
                *other.as_mut_ptr().add(off) = mean;
            }
            off += 1;
        }
    }
}

/// Non-FMA AArch64 NEON `out[i] += input[i] * gains[i]` (#6569): separate
/// `vmulq_f32` and `vaddq_f32` (never FMA) so rounding matches IEEE-754
/// scalar `o + inp * g` bit for bit.
pub(crate) fn mix_add_slice(out: &mut [f32], input: &[f32], gains: &[f32]) {
    let len = out.len().min(input.len()).min(gains.len());
    let mut i = 0usize;
    let out_ptr = out.as_mut_ptr();
    let in_ptr = input.as_ptr();
    let g_ptr = gains.as_ptr();

    while i + 8 <= len {
        // SAFETY: NEON is mandatory on AArch64; `i + 8 <= len` stays within
        // all three slices.
        unsafe {
            let o0 = vld1q_f32(out_ptr.add(i));
            let a0 = vld1q_f32(in_ptr.add(i));
            let g0 = vld1q_f32(g_ptr.add(i));
            let o1 = vld1q_f32(out_ptr.add(i + 4));
            let a1 = vld1q_f32(in_ptr.add(i + 4));
            let g1 = vld1q_f32(g_ptr.add(i + 4));
            let r0 = vaddq_f32(o0, vmulq_f32(a0, g0));
            let r1 = vaddq_f32(o1, vmulq_f32(a1, g1));
            vst1q_f32(out_ptr.add(i), r0);
            vst1q_f32(out_ptr.add(i + 4), r1);
        }
        i += 8;
    }
    while i + 4 <= len {
        // SAFETY: `i + 4 <= len` stays within all three slices.
        unsafe {
            let o0 = vld1q_f32(out_ptr.add(i));
            let a0 = vld1q_f32(in_ptr.add(i));
            let g0 = vld1q_f32(g_ptr.add(i));
            let r0 = vaddq_f32(o0, vmulq_f32(a0, g0));
            vst1q_f32(out_ptr.add(i), r0);
        }
        i += 4;
    }
    if i < len {
        crate::transition_audio::mix_add_slice_scalar(
            &mut out[i..len],
            &input[i..len],
            &gains[i..len],
        );
    }
}
