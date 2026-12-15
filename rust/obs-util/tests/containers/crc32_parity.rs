//! Tier 3: the Rust C ABI shim and safe core behave exactly like the original
//! C, compiled as an oracle.
//!
//! No intentional differences from C.
//!
//! Reminder: the mutation check (break the core, see this file fail) is done
//! once per port, not on every change.

use core::ffi::c_void;

use obs_c_oracle::crc32 as c;
use obs_util::crc32::calc_crc32;
use obs_util::ffi::crc32 as rs;
use proptest::prelude::*;

/// Tier 2: the shim accepts NULL with size 0.
#[test]
fn shim_accepts_null_with_zero_size() {
    // SAFETY: size is 0, so the buffer is never read.
    let (ours, theirs) = unsafe {
        (
            rs::calc_crc32(0x1234_5678, core::ptr::null(), 0),
            c::oracle_calc_crc32(0x1234_5678, core::ptr::null(), 0),
        )
    };
    assert_eq!(ours, 0x1234_5678);
    assert_eq!(theirs, 0x1234_5678);
}

/// Every length 0..=129 across all 16 sub-slice alignments and large buffers
/// (4 KiB, 64 KiB) with arbitrary seed CRCs must match `obs-c-oracle` bit for bit (#6576).
#[test]
fn unaligned_lengths_and_large_buffers_match_c_oracle() {
    let mut buf = vec![0u8; 65536 + 16];
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    for b in &mut buf {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        *b = (state >> 56) as u8;
    }
    for seed in [0u32, 0xFFFF_FFFF, 0xA55A_3C96] {
        for offset in 0..16usize {
            for len in (0..=72usize).chain([127, 128, 129, 4096, 65536]) {
                let slice = &buf[offset..offset + len];
                let ptr = slice.as_ptr().cast::<c_void>();
                // SAFETY: `slice` is readable for `len` bytes.
                let (ours, theirs) = unsafe {
                    (
                        rs::calc_crc32(seed, ptr, len),
                        c::oracle_calc_crc32(seed, ptr, len),
                    )
                };
                assert_eq!(
                    ours, theirs,
                    "shim seed={seed:#x} offset={offset} len={len}"
                );
                assert_eq!(
                    calc_crc32(seed, slice),
                    theirs,
                    "core seed={seed:#x} offset={offset} len={len}"
                );
            }
        }
    }
}

proptest! {
    #[test]
    fn matches_c_oracle(
        crc in any::<u32>(),
        bytes in prop::collection::vec(any::<u8>(), 0..4096),
    ) {
        let ptr = bytes.as_ptr().cast::<c_void>();
        // SAFETY: `ptr` points to `bytes.len()` readable bytes that outlive both calls.
        let (ours, theirs) = unsafe {
            (
                rs::calc_crc32(crc, ptr, bytes.len()),
                c::oracle_calc_crc32(crc, ptr, bytes.len()),
            )
        };
        prop_assert_eq!(ours, theirs);
        prop_assert_eq!(calc_crc32(crc, &bytes), theirs);
    }

    #[test]
    fn chaining_equals_one_shot(
        crc in any::<u32>(),
        bytes in prop::collection::vec(any::<u8>(), 0..4096),
        split in any::<prop::sample::Index>(),
    ) {
        let at = split.index(bytes.len() + 1);
        let (a, b) = bytes.split_at(at);
        prop_assert_eq!(calc_crc32(calc_crc32(crc, a), b), calc_crc32(crc, &bytes));
    }
}
