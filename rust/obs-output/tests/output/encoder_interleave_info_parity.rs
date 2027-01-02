//! Tier 3: the original extracted `obs_encoder_interleave_info()` versus the
//! Rust shim on two recording fixture encoders
//! (oracle/encoder_interleave_info.c), through the real-named adapters.
//! Compared: the four fields returned, the adapters' reads ('N', 'D', 'F',
//! 'G', once each in the original's initializer order), and both encoders
//! byte for byte afterwards, over any values and either encoder, with a
//! NULL or non-NULL group, extremes, and an encoder's unrelated state set.
//!
//! The real-header layout check pins the four fields the adapters touch,
//! and the adapters are checked against the real struct.
//!
//! No intentional differences. Mutants show the probe catches a swapped
//! timebase, a reordered read, a missing read, a masked numerator, a clamped
//! frame size, a NULL group, and an encoder written behind the caller's
//! back.
#![allow(unsafe_code)]

use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};
use core::ptr;

use obs_c_oracle::encoder_interleave_info::{
    BAD_ARGS, DIFF_ENCODERS, DIFF_INFO, DIFF_TRACE, EiCase, EiInfo, EiLayout, Query, SECOND,
    oracle_encoder_interleave_info_adapters, oracle_encoder_interleave_info_layout,
    oracle_encoder_interleave_info_original, oracle_encoder_interleave_info_probe,
};
use obs_output::ffi::encoder_interleave_info::obs_encoder_interleave_info;
use proptest::prelude::*;

// The real-named field adapters, from obs-encoder-interleave-info-fields.c.h
// (compiled by libobs in the real build, oracle/encoder_interleave_info.c in
// the oracle build).
unsafe extern "C" {
    fn oracle_encoder_interleave_info_timebase_num(encoder: *const c_void) -> u32;
    fn oracle_encoder_interleave_info_timebase_den(encoder: *const c_void) -> u32;
    fn oracle_encoder_interleave_info_framesize(encoder: *const c_void) -> usize;
    fn obs_encoder_interleave_info_group(encoder: *const c_void) -> *mut c_void;
}

/// The test's values, including both extremes.
const U32_VALUES: [u32; 6] = [0, 1, 2, 30, u32::MAX - 1, u32::MAX];
const SIZE_VALUES: [usize; 6] = [0, 1, 2, 1024, usize::MAX - 1, usize::MAX];

/// The Rust shim, in the oracle's case shape: the export's four fields,
/// copied one by one (the two `#[repr(C)]` structs share their layout).
unsafe extern "C" fn shim(encoder: *const c_void) -> EiInfo {
    // SAFETY: caller contract; the probe passes one of its fixture encoders.
    let info = unsafe { obs_encoder_interleave_info(encoder) };
    EiInfo {
        timebase_num: info.timebase_num,
        timebase_den: info.timebase_den,
        framesize: info.framesize,
        group: info.group,
    }
}

fn group_at(address: usize) -> *mut c_void {
    ptr::without_provenance_mut(address)
}

fn probe(query: Query, case: &EiCase) -> u32 {
    // SAFETY: the oracle arms its own fixture encoders for each run.
    unsafe { oracle_encoder_interleave_info_probe(query, &raw const *case) }
}

#[test]
fn real_header_layout_and_adapters() {
    let mut layout = EiLayout::default();
    // SAFETY: `layout` is writable; the oracle writes every field.
    unsafe { oracle_encoder_interleave_info_layout(&raw mut layout) };
    assert_eq!(layout.framesize_size, size_of::<usize>());
    assert_eq!(layout.timebase_num_size, size_of::<u32>());
    assert_eq!(layout.timebase_den_size, size_of::<u32>());
    assert_eq!(layout.encoder_group_size, size_of::<*mut c_void>());
    assert_eq!(layout.framesize_offset % align_of::<usize>(), 0);
    assert_eq!(layout.timebase_num_offset % align_of::<u32>(), 0);
    assert_eq!(layout.timebase_den_offset % align_of::<u32>(), 0);
    assert_eq!(layout.encoder_group_offset % align_of::<*mut c_void>(), 0);
    assert!(layout.framesize_offset < layout.timebase_num_offset);
    assert!(layout.timebase_num_offset < layout.timebase_den_offset);
    assert!(layout.timebase_den_offset < layout.encoder_group_offset);
    // The oracle's mirror of `struct obs_encoder_interleave_info` and the
    // port's `#[repr(C)]` struct have the same layout.
    assert_eq!(
        size_of::<obs_encoder_interleave_info>(),
        size_of::<EiInfo>()
    );
    assert_eq!(
        align_of::<obs_encoder_interleave_info>(),
        align_of::<EiInfo>()
    );
    assert_eq!(
        offset_of!(obs_encoder_interleave_info, timebase_num),
        offset_of!(EiInfo, timebase_num)
    );
    assert_eq!(
        offset_of!(obs_encoder_interleave_info, timebase_den),
        offset_of!(EiInfo, timebase_den)
    );
    assert_eq!(
        offset_of!(obs_encoder_interleave_info, framesize),
        offset_of!(EiInfo, framesize)
    );
    assert_eq!(
        offset_of!(obs_encoder_interleave_info, group),
        offset_of!(EiInfo, group)
    );
    // SAFETY: no arguments; the oracle resets and reads its own fixture.
    assert!(
        unsafe { oracle_encoder_interleave_info_adapters() },
        "each adapter reads its own field, in order, and changes nothing"
    );
}

#[test]
fn original_matches_the_characterization() {
    let cases = [
        (
            EiInfo {
                timebase_num: 1,
                timebase_den: 30,
                framesize: 0,
                group: group_at(0),
            },
            EiInfo {
                timebase_num: 1001,
                timebase_den: 48_000,
                framesize: 1024,
                group: group_at(0x1234_5678),
            },
            SECOND,
        ),
        (
            EiInfo {
                timebase_num: u32::MAX,
                timebase_den: 0,
                framesize: usize::MAX,
                group: group_at(usize::MAX),
            },
            EiInfo {
                timebase_num: u32::MAX - 1,
                timebase_den: u32::MAX,
                framesize: usize::MAX - 1,
                group: group_at(0),
            },
            0,
        ),
        (
            EiInfo {
                timebase_num: 0,
                timebase_den: 1,
                framesize: 1,
                group: group_at(1),
            },
            EiInfo {
                timebase_num: 2,
                timebase_den: 2,
                framesize: 2,
                group: group_at(2),
            },
            SECOND,
        ),
    ];
    for (first, second, flags) in cases {
        let case = EiCase {
            first,
            second,
            flags,
        };
        let mut untouched = false;
        // SAFETY: the oracle arms and reads its own fixture encoders.
        let got =
            unsafe { oracle_encoder_interleave_info_original(&raw const case, &raw mut untouched) };
        let expected = if flags & SECOND != 0 { second } else { first };
        assert_eq!(got.timebase_num, expected.timebase_num);
        assert_eq!(got.timebase_den, expected.timebase_den);
        assert_eq!(got.framesize, expected.framesize);
        assert_eq!(got.group, expected.group);
        assert!(untouched, "the original leaves the encoders unchanged");
    }
}

#[test]
fn characterized_edges() {
    for num in U32_VALUES {
        for den in [0, 1, u32::MAX] {
            for framesize in SIZE_VALUES {
                for group_addr in [0, 1, usize::MAX] {
                    for flags in [0, SECOND] {
                        let case = EiCase {
                            first: EiInfo {
                                timebase_num: num,
                                timebase_den: den,
                                framesize,
                                group: group_at(group_addr),
                            },
                            second: EiInfo {
                                timebase_num: !num,
                                timebase_den: !den,
                                framesize: !framesize,
                                group: group_at(!group_addr),
                            },
                            flags,
                        };
                        assert_eq!(
                            probe(shim, &case),
                            0,
                            "{num} {den} {framesize} {group_addr} {flags:#x}"
                        );
                    }
                }
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: obs_c_oracle::parity::cases(512), failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn any_case_matches_c(
        first_num in any::<u32>(),
        first_den in any::<u32>(),
        first_size in any::<usize>(),
        first_group in any::<usize>(),
        second_num in any::<u32>(),
        second_den in any::<u32>(),
        second_size in any::<usize>(),
        second_group in any::<usize>(),
        flags in 0u8..2,
    ) {
        let case = EiCase {
            first: EiInfo {
                timebase_num: first_num,
                timebase_den: first_den,
                framesize: first_size,
                group: group_at(first_group),
            },
            second: EiInfo {
                timebase_num: second_num,
                timebase_den: second_den,
                framesize: second_size,
                group: group_at(second_group),
            },
            flags,
        };
        prop_assert_eq!(probe(shim, &case), 0);
    }
}

#[test]
fn bad_arguments_are_reported() {
    // SAFETY: a NULL case is rejected before the oracle touches it.
    let diff = unsafe { oracle_encoder_interleave_info_probe(shim, ptr::null()) };
    assert_eq!(diff, BAD_ARGS);
}

// ---------------------------------------------------------------------------
// mutants, over the same adapters

/// The unbroken query, written directly over the adapters.
unsafe extern "C" fn unbroken(encoder: *const c_void) -> EiInfo {
    // SAFETY: mutants run only inside the probe, on its fixture encoders.
    unsafe {
        let timebase_num = oracle_encoder_interleave_info_timebase_num(encoder);
        let timebase_den = oracle_encoder_interleave_info_timebase_den(encoder);
        let framesize = oracle_encoder_interleave_info_framesize(encoder);
        let group = obs_encoder_interleave_info_group(encoder);
        EiInfo {
            timebase_num,
            timebase_den,
            framesize,
            group,
        }
    }
}

/// Reads in order, but swaps the two timebase fields in the result.
unsafe extern "C" fn swapped(encoder: *const c_void) -> EiInfo {
    // SAFETY: as in `unbroken`.
    unsafe {
        let timebase_den = oracle_encoder_interleave_info_timebase_num(encoder);
        let timebase_num = oracle_encoder_interleave_info_timebase_den(encoder);
        let framesize = oracle_encoder_interleave_info_framesize(encoder);
        let group = obs_encoder_interleave_info_group(encoder);
        EiInfo {
            timebase_num,
            timebase_den,
            framesize,
            group,
        }
    }
}

/// Reads the four fields in the wrong order.
unsafe extern "C" fn reversed(encoder: *const c_void) -> EiInfo {
    // SAFETY: as in `unbroken`.
    unsafe {
        let framesize = oracle_encoder_interleave_info_framesize(encoder);
        let timebase_num = oracle_encoder_interleave_info_timebase_num(encoder);
        let timebase_den = oracle_encoder_interleave_info_timebase_den(encoder);
        let group = obs_encoder_interleave_info_group(encoder);
        EiInfo {
            timebase_num,
            timebase_den,
            framesize,
            group,
        }
    }
}

/// Skips the group read and reports NULL.
unsafe extern "C" fn missing_read(encoder: *const c_void) -> EiInfo {
    // SAFETY: as in `unbroken`.
    unsafe {
        let timebase_num = oracle_encoder_interleave_info_timebase_num(encoder);
        let timebase_den = oracle_encoder_interleave_info_timebase_den(encoder);
        let framesize = oracle_encoder_interleave_info_framesize(encoder);
        EiInfo {
            timebase_num,
            timebase_den,
            framesize,
            group: ptr::null_mut(),
        }
    }
}

/// Keeps only the low 16 bits of `timebase_num`.
unsafe extern "C" fn masked_num(encoder: *const c_void) -> EiInfo {
    // SAFETY: as in `unbroken`.
    unsafe {
        let timebase_num = oracle_encoder_interleave_info_timebase_num(encoder) & 0xffff;
        let timebase_den = oracle_encoder_interleave_info_timebase_den(encoder);
        let framesize = oracle_encoder_interleave_info_framesize(encoder);
        let group = obs_encoder_interleave_info_group(encoder);
        EiInfo {
            timebase_num,
            timebase_den,
            framesize,
            group,
        }
    }
}

/// Clamps `framesize` to 16 bits.
unsafe extern "C" fn clamped_framesize(encoder: *const c_void) -> EiInfo {
    // SAFETY: as in `unbroken`.
    unsafe {
        let timebase_num = oracle_encoder_interleave_info_timebase_num(encoder);
        let timebase_den = oracle_encoder_interleave_info_timebase_den(encoder);
        let framesize = oracle_encoder_interleave_info_framesize(encoder).min(0xffff);
        let group = obs_encoder_interleave_info_group(encoder);
        EiInfo {
            timebase_num,
            timebase_den,
            framesize,
            group,
        }
    }
}

/// Reads in order, but always reports a NULL group.
unsafe extern "C" fn null_group(encoder: *const c_void) -> EiInfo {
    // SAFETY: as in `unbroken`.
    unsafe {
        let info = unbroken(encoder);
        EiInfo {
            group: ptr::null_mut(),
            ..info
        }
    }
}

/// Reads in order, then writes the encoder's `timebase_num`.
unsafe extern "C" fn mutates_encoder(encoder: *const c_void) -> EiInfo {
    // SAFETY: as in `unbroken`; the fixture encoder is mutable storage the
    // probe re-arms on the next run, and the write lands on its own
    // `timebase_num` at the offset the real header reports.
    unsafe {
        let info = unbroken(encoder);
        let mut layout = EiLayout::default();
        oracle_encoder_interleave_info_layout(&raw mut layout);
        let field = encoder
            .cast::<u8>()
            .cast_mut()
            .add(layout.timebase_num_offset)
            .cast::<u32>();
        *field = (*field).wrapping_add(1);
        info
    }
}

#[test]
fn mutants_are_caught() {
    let sweep = |query: Query| {
        let mut diff = 0;
        for num in [0, 1, 2, 0x1234_5678, u32::MAX] {
            for den in [0, 1, 30, 0x9abc_def0, u32::MAX] {
                for framesize in [0, 1, 1024, usize::MAX] {
                    for group_addr in [0usize, 0x1000, usize::MAX] {
                        for flags in [0, SECOND] {
                            let case = EiCase {
                                first: EiInfo {
                                    timebase_num: num,
                                    timebase_den: den,
                                    framesize,
                                    group: group_at(group_addr),
                                },
                                second: EiInfo {
                                    timebase_num: !num,
                                    timebase_den: !den,
                                    framesize: !framesize,
                                    group: group_at(!group_addr),
                                },
                                flags,
                            };
                            diff |= probe(query, &case);
                        }
                    }
                }
            }
        }
        diff
    };
    // The unbroken adapters and the real shim pass the same sweep.
    assert_eq!(sweep(unbroken), 0);
    assert_eq!(sweep(shim), 0, "the shim leaves the encoders unchanged");
    for (name, mutant, expected) in [
        ("swapped", swapped as Query, DIFF_INFO),
        ("reversed", reversed, DIFF_TRACE),
        ("missing_read", missing_read, DIFF_INFO | DIFF_TRACE),
        ("masked_num", masked_num, DIFF_INFO),
        ("clamped_framesize", clamped_framesize, DIFF_INFO),
        ("null_group", null_group, DIFF_INFO),
        ("mutates_encoder", mutates_encoder, DIFF_ENCODERS),
    ] {
        let diff = sweep(mutant);
        assert_eq!(diff, expected, "{name}: diff {diff:#x}");
    }
}
