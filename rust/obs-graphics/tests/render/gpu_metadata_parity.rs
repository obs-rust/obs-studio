//! Tier 3: original C, real graphics layouts, and production field adapters.
//! No intentional differences. The strings are borrowed identities: both sides
//! return the very pointer the backend recorded, NULL included, and the shim
//! allocates nothing (`bnum_allocs` is unchanged by every ported call). That
//! counter is process-wide, so each test runs in its own process.
use obs_c_oracle as _;
use obs_graphics::ffi::gpu_metadata as rust;
use obs_util::ffi::bmem::{bfree, bmalloc, bnum_allocs};
use proptest::prelude::*;
use std::ffi::{CStr, c_char};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};

unsafe extern "C" {
    fn oracle_gs_get_driver_version() -> *const c_char;
    fn oracle_gs_get_renderer() -> *const c_char;
    fn oracle_gs_get_gpu_dmem() -> u64;
    fn oracle_gs_get_gpu_smem() -> u64;
    fn oracle_gpu_metadata_reset(
        context: bool,
        driver_version: bool,
        renderer: bool,
        dmem: bool,
        smem: bool,
        driver_value: *const c_char,
        renderer_value: *const c_char,
        dmem_value: u64,
        smem_value: u64,
    );
    fn oracle_gpu_metadata_driver_calls() -> u32;
    fn oracle_gpu_metadata_renderer_calls() -> u32;
    fn oracle_gpu_metadata_dmem_calls() -> u32;
    fn oracle_gpu_metadata_smem_calls() -> u32;
    fn oracle_gpu_metadata_logs() -> u32;
    fn oracle_gpu_metadata_level() -> i32;
    fn oracle_gpu_metadata_log() -> *const c_char;
}

const NAMES: [&str; 4] = [
    "gs_get_driver_version",
    "gs_get_renderer",
    "gs_get_gpu_dmem",
    "gs_get_gpu_smem",
];

/// The backend strings the recording callbacks return, by identity.
const fn text(index: usize) -> *const c_char {
    match index {
        0 => ptr::null(),
        1 => c"".as_ptr(),
        2 => c"owned by the backend".as_ptr(),
        3 => c"static renderer".as_ptr(),
        4 => c"driver 1.2.3".as_ptr(),
        _ => ptr::null(),
    }
}

#[derive(Clone, Copy, Debug)]
struct Step {
    context: bool,
    driver_version: bool,
    renderer: bool,
    dmem: bool,
    smem: bool,
    text: usize,
    dmem_value: u64,
    smem_value: u64,
}

#[derive(Debug, PartialEq, Eq)]
struct Observed {
    value: u64,
    driver_calls: u32,
    renderer_calls: u32,
    dmem_calls: u32,
    smem_calls: u32,
    logs: u32,
    level: i32,
    message: Vec<u8>,
}

fn run(ported: bool, step: Step, slot: usize) -> Observed {
    // SAFETY: the fixture, context, logging and recording callbacks are all
    // thread-local. Every live query has its optional callback, checked first.
    unsafe {
        oracle_gpu_metadata_reset(
            step.context,
            step.driver_version,
            step.renderer,
            step.dmem,
            step.smem,
            text(step.text),
            text(step.text),
            step.dmem_value,
            step.smem_value,
        );
        let allocs = bnum_allocs();
        let value = match (ported, slot) {
            (false, 0) => oracle_gs_get_driver_version() as usize as u64,
            (false, 1) => oracle_gs_get_renderer() as usize as u64,
            (false, 2) => oracle_gs_get_gpu_dmem(),
            (false, 3) => oracle_gs_get_gpu_smem(),
            (true, 0) => rust::gs_get_driver_version() as usize as u64,
            (true, 1) => rust::gs_get_renderer() as usize as u64,
            (true, 2) => rust::gs_get_gpu_dmem(),
            (true, 3) => rust::gs_get_gpu_smem(),
            _ => panic!("slot {slot} is not a GPU metadata query"),
        };
        if ported {
            assert_eq!(bnum_allocs(), allocs, "the shim never allocates");
        }
        Observed {
            value,
            driver_calls: oracle_gpu_metadata_driver_calls(),
            renderer_calls: oracle_gpu_metadata_renderer_calls(),
            dmem_calls: oracle_gpu_metadata_dmem_calls(),
            smem_calls: oracle_gpu_metadata_smem_calls(),
            logs: oracle_gpu_metadata_logs(),
            level: oracle_gpu_metadata_level(),
            message: CStr::from_ptr(oracle_gpu_metadata_log())
                .to_bytes()
                .to_vec(),
        }
    }
}

fn compare(step: Step, slot: usize) {
    let original = run(false, step, slot);
    let ported = run(true, step, slot);
    assert_eq!(ported, original, "{step:?} slot {slot}");

    let callback = match slot {
        0 => step.driver_version,
        1 => step.renderer,
        2 => step.dmem,
        _ => step.smem,
    };
    let mut calls = [0; 4];
    if !step.context {
        assert_eq!(ported.value, 0);
        assert_eq!(
            (
                ported.driver_calls,
                ported.renderer_calls,
                ported.dmem_calls,
                ported.smem_calls
            ),
            (0, 0, 0, 0)
        );
        assert_eq!((ported.logs, ported.level), (1, 400));
        assert_eq!(
            ported.message,
            format!("{}: called while not in a graphics context", NAMES[slot]).as_bytes()
        );
        return;
    }

    assert_eq!(ported.logs, 0, "no context-less call was made");
    assert_eq!(ported.level, 0);
    assert!(ported.message.is_empty());
    calls[slot] = u32::from(callback);
    assert_eq!(
        (
            ported.driver_calls,
            ported.renderer_calls,
            ported.dmem_calls,
            ported.smem_calls
        ),
        (calls[0], calls[1], calls[2], calls[3]),
        "only the called slot dispatches"
    );
    let expected = if !callback {
        0
    } else {
        match slot {
            0 | 1 => text(step.text) as usize as u64,
            2 => step.dmem_value,
            _ => step.smem_value,
        }
    };
    assert_eq!(ported.value, expected);
}

/// The allocation counter is process-wide, and the other tests in this
/// executable allocate too: in the parent, re-exec the test `name` of this
/// module alone, in this same test executable, and return false; in that
/// child, return true.
fn in_own_process(name: &str) -> bool {
    const CHILD: &str = "OBS_GPU_METADATA_PARITY_CHILD";
    if std::env::var_os(CHILD).is_some() {
        return true;
    }
    let name = format!("{}::{name}", module_path!());
    let name = name.split_once("::").unwrap().1;
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture", "--test-threads=1"])
        .env(CHILD, "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("running 1 test"), "{stdout}");
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    false
}

#[test]
fn characterized_matrix_matches_c() {
    if !in_own_process("characterized_matrix_matches_c") {
        return;
    }
    let memories = [
        (0, 0),
        (1024, 2048),
        (u64::MAX, 0),
        (0x8000_0000_0000_0000, 0x0123_4567_89ab_cdef),
    ];
    for context in [false, true] {
        for mask in 0u8..16 {
            for slot in 0..4 {
                for text_index in 0..5 {
                    for (dmem_value, smem_value) in memories {
                        compare(
                            Step {
                                context,
                                driver_version: mask & 1 != 0,
                                renderer: mask & 2 != 0,
                                dmem: mask & 4 != 0,
                                smem: mask & 8 != 0,
                                text: text_index,
                                dmem_value,
                                smem_value,
                            },
                            slot,
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn random_queries_match_c() {
    if !in_own_process("random_queries_match_c") {
        return;
    }
    let steps = prop::collection::vec(
        (
            any::<bool>(),
            any::<u8>(),
            0..4usize,
            0..5usize,
            any::<u64>(),
            any::<u64>(),
        ),
        1..=16,
    );
    let config = ProptestConfig {
        cases: obs_c_oracle::parity::cases(128),
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    let result = proptest::test_runner::TestRunner::new(config).run(&steps, |steps| {
        for (context, mask, slot, text_index, dmem_value, smem_value) in steps {
            compare(
                Step {
                    context,
                    driver_version: mask & 1 != 0,
                    renderer: mask & 2 != 0,
                    dmem: mask & 4 != 0,
                    smem: mask & 8 != 0,
                    text: text_index,
                    dmem_value,
                    smem_value,
                },
                slot,
            );
        }
        Ok(())
    });
    if let Err(error) = result {
        panic!("{error}");
    }
}

/// `cargo test` runs the tests of this executable as threads of one process,
/// and many of them allocate: that must not fail the cases above (#7855).
#[test]
fn cases_hold_while_other_threads_allocate() {
    struct StopOnDrop<'a>(&'a AtomicBool);
    impl Drop for StopOnDrop<'_> {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    let stop = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    // SAFETY: each block is freed once, by this thread.
                    unsafe { bfree(bmalloc(1)) };
                }
            });
        }
        // Also when a case panics: the scope joins its threads.
        let _stop = StopOnDrop(&stop);
        characterized_matrix_matches_c();
        random_queries_match_c();
    });
}
