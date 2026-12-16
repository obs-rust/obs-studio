//! Tier 3: `obs_core::win_crash_handler`'s crash handler decisions against
//! the original C.
//!
//! `obs-c-oracle` compiles the unchanged
//! `libobs/obs-win-crash-handler-rules.c.h` with its three functions renamed
//! `oracle_*`, and the crash report rules they call renamed with them, so the
//! whole chain on the C side is C (it takes no Windows type, so every host
//! builds it). Every test runs the safe core and the C on the same input and
//! compares the results exactly, the C's `bool` as the byte it returns.
//!
//! - the gate over both of its inputs;
//! - `write_thread_trace()` over the edge ids, both passes and three
//!   processes;
//! - the masks over the edge values and a frame that sits at them;
//! - proptests over all of it.
//!
//! No input is skipped on any host: the decisions divide nothing. No
//! intentional differences.

use obs_c_oracle::win_crash_handler_rules as oracle;
use obs_core::ffi::win_crash_handler as shim;
use obs_core::win_crash_handler::{MaskFrame, mask_frame, pass_on, thread_trace};
use proptest::prelude::*;

/// Values an address, a frame value or a size often sits at.
const EDGES: &[u64] = &[
    0,
    1,
    2,
    0xF,
    0x10,
    0xF_FFFF_FFFF,
    0x1F_FFFF_FFFF,
    0xFFFF_FFFF,
    0x1_0000_0000,
    0x7FFF_FFFF_FFFF_FFFF,
    u64::MAX - 1,
    u64::MAX,
];

/// Thread and process ids: the crashed thread is compared against them.
const IDS: &[u32] = &[0, 1, 0x10, 0x11, 0x7FFF_FFFF, u32::MAX];

/// The process the filter runs in, in the thread cases.
const HERE: u32 = 0x100;

#[test]
fn gate_matches_the_c() {
    for debugger in [false, true] {
        for inside in [false, true] {
            // SAFETY: plain values.
            let expected =
                unsafe { oracle::oracle_obs_win_crash_handler_pass_on(debugger, inside) };
            assert_eq!(
                pass_on(debugger, inside),
                expected != 0,
                "debugger={debugger} inside={inside}"
            );
        }
    }
}

#[test]
fn thread_traces_match_the_c() {
    for first_pass in [false, true] {
        for thread_id in IDS {
            for owner in [0, HERE, u32::MAX] {
                for current_thread in IDS {
                    for current_process in [0, HERE, u32::MAX] {
                        // SAFETY: plain values.
                        let expected = unsafe {
                            oracle::oracle_obs_win_crash_handler_thread_trace(
                                first_pass,
                                *thread_id,
                                owner,
                                *current_thread,
                                current_process,
                            )
                        };
                        let thread = thread_trace(
                            first_pass,
                            *thread_id,
                            owner,
                            *current_thread,
                            current_process,
                        );
                        let case = format!(
                            "first_pass={first_pass} thread={thread_id} owner={owner} \
                             current_thread={current_thread} process={current_process}"
                        );
                        assert_eq!(thread.traced, expected.traced != 0, "{case}");
                        assert_eq!(thread.crashed, expected.crashed != 0, "{case}");
                    }
                }
            }
        }
    }
}

#[test]
fn masks_match_the_c() {
    let mut frames = vec![
        MaskFrame {
            stack: 0,
            pc: 0,
            params: [0; 4],
        },
        MaskFrame {
            stack: 0x1F_FFFF_FFFF,
            pc: 0xF_FFFF_FFFF,
            params: [0x1_0000_0000, 0xFFFF_FFFF, 0, u64::MAX],
        },
    ];
    for &value in EDGES {
        frames.push(MaskFrame {
            stack: value,
            pc: value,
            params: [value; 4],
        });
        frames.push(MaskFrame {
            stack: value,
            pc: u64::MAX - value,
            params: [value, u64::MAX - value, value, u64::MAX - value],
        });
    }

    for frame in frames {
        // SAFETY: plain values.
        let expected = unsafe {
            oracle::oracle_obs_win_crash_handler_mask_frame(oracle::frame {
                stack: frame.stack,
                pc: frame.pc,
                params: frame.params,
            })
        };
        let masked = mask_frame(frame);
        assert_eq!(
            (masked.stack, masked.pc, masked.params),
            (expected.stack, expected.pc, expected.params),
            "{frame:?}"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 4096, ..ProptestConfig::default() })]

    /// Any thread and process, both passes.
    #[test]
    fn edge_thread_rules_match_the_c(
        first_pass: bool,
        thread_id: u32,
        owner: u32,
        current_thread: u32,
        current_process: u32,
    ) {
        // SAFETY: plain values.
        let expected = unsafe {
            oracle::oracle_obs_win_crash_handler_thread_trace(
                first_pass,
                thread_id,
                owner,
                current_thread,
                current_process,
            )
        };
        let thread = thread_trace(first_pass, thread_id, owner, current_thread, current_process);
        prop_assert_eq!(thread.traced, expected.traced != 0);
        prop_assert_eq!(thread.crashed, expected.crashed != 0);
    }

    /// Any frame value: the masks are the C's.
    #[test]
    fn edge_masks_match_the_c(stack: u64, pc: u64, params: [u64; 4]) {
        // SAFETY: plain values.
        let expected = unsafe {
            oracle::oracle_obs_win_crash_handler_mask_frame(oracle::frame { stack, pc, params })
        };
        let masked = mask_frame(MaskFrame { stack, pc, params });
        prop_assert_eq!(
            (masked.stack, masked.pc, masked.params),
            (expected.stack, expected.pc, expected.params)
        );
    }
}

/// The exported shims: the same decisions across the C ABI, so the `bool`
/// returns and the 48-byte struct returned by value are exercised as the C
/// rules call them. The oracle above cannot cover this: it renames the C's
/// own definitions, so nothing else reaches `obs_core::ffi::win_crash_handler`.
#[test]
fn shims_answer_as_the_core_does() {
    for debugger in [false, true] {
        for inside in [false, true] {
            assert_eq!(
                shim::obs_win_crash_handler_pass_on(debugger, inside),
                pass_on(debugger, inside),
                "pass_on({debugger}, {inside})"
            );
        }
    }

    for first_pass in [false, true] {
        for &thread_id in IDS {
            for &owner in IDS {
                for &current_thread in IDS {
                    let core = thread_trace(first_pass, thread_id, owner, current_thread, HERE);
                    let exported = shim::obs_win_crash_handler_thread_trace(
                        first_pass,
                        thread_id,
                        owner,
                        current_thread,
                        HERE,
                    );
                    assert_eq!(
                        (exported.traced, exported.crashed),
                        (core.traced, core.crashed),
                        "thread_trace({first_pass}, {thread_id}, {owner}, {current_thread}, {HERE})"
                    );
                }
            }
        }
    }

    for &stack in EDGES {
        for pc in [0, 1, 0x7FFF_FFFF, u64::MAX] {
            let params = [stack, pc, stack ^ pc, u64::MAX - stack];
            let core = mask_frame(MaskFrame { stack, pc, params });
            let exported =
                shim::obs_win_crash_handler_mask_frame(shim::obs_win_crash_handler_frame {
                    stack,
                    pc,
                    params,
                });
            assert_eq!(
                (exported.stack, exported.pc, exported.params),
                (core.stack, core.pc, core.params),
                "mask_frame({stack}, {pc}, {params:?})"
            );
        }
    }
}
