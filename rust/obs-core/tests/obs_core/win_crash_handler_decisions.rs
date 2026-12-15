//! Tier 1: `obs_core::win_crash_handler`'s crash handler decisions.
//!
//! The decisions were moved out of `libobs/obs-win-crash-handler.c.h`
//! unchanged into `libobs/obs-win-crash-handler-rules.c.h` (the commit before
//! this one), so the `steps_*` cases take their values and their expectations
//! from that C's expressions, one case per decision, in the C's order. There
//! is no cmocka fixture to port 1:1: the decisions run inside the unhandled
//! exception filter, so the C is characterized from Rust instead
//! (`win_crash_handler_decisions_parity.rs`, Tier 3), and these cases are
//! written from the C by hand.
//!
//! The report text of the same filter is characterized next to this file, in
//! `win_crash_handler.rs` and `win_crash_handler_parity.rs`.
//!
//! The `edge_*` cases are new: proptests over any frame, thread and process,
//! against models written from the C's expressions.

use obs_core::win_crash_handler::{MaskFrame, mask_frame, pass_on, thread_trace};
use proptest::prelude::*;

#[test]
fn steps_gate() {
    // if (obs_win_crash_report_pass_on(IsDebuggerPresent(), &inside_handler))
    // 	return EXCEPTION_CONTINUE_SEARCH;
    assert!(!pass_on(false, false));
    assert!(pass_on(false, true));
    assert!(pass_on(true, false));
    assert!(pass_on(true, true));
}

/// A snapshot entry: the thread's id and the process that owns it.
#[derive(Clone, Copy, Debug)]
struct Entry {
    thread_id: u32,
    owner: u32,
}

/// The process the filter runs in.
const HERE: u32 = 0x100;
/// Another process whose thread the snapshot also holds.
const ELSEWHERE: u32 = 0x200;

/// write_thread_traces()'s snapshot, in the order CreateToolhelp32Snapshot()
/// returned it, with the thread that crashed among the entries.
const SNAPSHOT: [Entry; 3] = [
    Entry {
        thread_id: 0x10,
        owner: HERE,
    },
    Entry {
        thread_id: 0x11,
        owner: HERE,
    },
    Entry {
        thread_id: 0x12,
        owner: ELSEWHERE,
    },
];

/// One pass of write_thread_traces(): the entries the report writes, in
/// snapshot order, each with whether it took the main trace.
fn traces(first_pass: bool, current_thread: u32, current_process: u32) -> Vec<(u32, bool)> {
    SNAPSHOT
        .iter()
        .filter_map(|entry| {
            let thread = thread_trace(
                first_pass,
                entry.thread_id,
                entry.owner,
                current_thread,
                current_process,
            );
            thread.traced.then_some((entry.thread_id, thread.crashed))
        })
        .collect()
}

#[test]
fn steps_thread_traces() {
    // The first pass writes the crashed thread alone, the second writes every
    // other thread of the process, and neither writes another process's.
    assert_eq!(traces(true, 0x11, HERE), [(0x11, true)]);
    assert_eq!(traces(false, 0x11, HERE), [(0x10, false)]);
    // A current thread the snapshot does not hold: the first pass writes
    // nothing, the second every entry of this process.
    assert_eq!(traces(true, 0x99, HERE), []);
    assert_eq!(traces(false, 0x99, HERE), [(0x10, false), (0x11, false)]);
    // The crashed thread belongs to another process: it is still skipped.
    assert_eq!(traces(true, 0x12, HERE), []);
    assert_eq!(traces(false, 0x12, HERE), [(0x10, false), (0x11, false)]);
    // The filter runs in another process: only that process's thread is
    // written, and only in the second pass.
    assert_eq!(traces(false, 0x10, ELSEWHERE), [(0x12, false)]);
}

#[test]
fn steps_masks() {
    // The 32-bit build's masks: 0xFFFFFFFFF on an address (36 bits),
    // 0xFFFFFFFF on a parameter (32 bits).
    let frame = MaskFrame {
        stack: 0x1F_FFFF_FFFF,
        pc: 0xF_FFFF_FFFF,
        params: [0x1_0000_0000, 0xFFFF_FFFF, 0, u64::MAX],
    };

    assert_eq!(
        mask_frame(frame),
        MaskFrame {
            stack: 0xF_FFFF_FFFF,
            pc: 0xF_FFFF_FFFF,
            params: [0, 0xFFFF_FFFF, 0, 0xFFFF_FFFF],
        }
    );
    let zero = MaskFrame {
        stack: 0,
        pc: 0,
        params: [0; 4],
    };
    assert_eq!(mask_frame(zero), zero);
}

proptest! {
    /// The masks are the C's: `value & 0xFFFFFFFFF` on the addresses,
    /// `value & 0xFFFFFFFF` on the parameters.
    #[test]
    fn edge_mask_frame(stack: u64, pc: u64, params: [u64; 4]) {
        let frame = mask_frame(MaskFrame { stack, pc, params });
        prop_assert_eq!(frame.stack, stack & 0xF_FFFF_FFFF);
        prop_assert_eq!(frame.pc, pc & 0xF_FFFF_FFFF);
        prop_assert_eq!(frame.params, params.map(|value| value & 0xFFFF_FFFF));
        // Masking twice is masking once: the handler writes the frame back
        // into its STACKFRAME64 and reads it again next time round.
        prop_assert_eq!(mask_frame(frame), frame);
    }

    /// A thread is traced by this pass and this process alone: the crashed
    /// thread in the first pass, every other one in the second.
    #[test]
    fn edge_thread_trace(
        first_pass: bool,
        thread_id: u32,
        owner: u32,
        current_thread: u32,
        current_process: u32,
    ) {
        let crashed = thread_id == current_thread;
        let traced = (if first_pass { crashed } else { !crashed }) && owner == current_process;
        let thread = thread_trace(first_pass, thread_id, owner, current_thread, current_process);
        prop_assert_eq!(thread.traced, traced);
        prop_assert_eq!(thread.crashed, crashed && traced);
    }
}
