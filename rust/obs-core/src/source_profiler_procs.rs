//! Safe core of `libobs/obs-source-profiler-procs.c.h`: the calldata seam in
//! front of the source profiler's run routines, and the clamp between them.
//!
//! The routines themselves are already Rust
//! ([`crate::source_profiler`], #5939); this unit is the four handlers
//! `obs_init_handlers()` registers on `obs->procs` for obs-websocket vendor
//! requests, obs-mcp and the frontend:
//!
//! - [`run_start`] reads `gpu` and `seconds`, clamps the seconds into the
//!   `uint32_t` the routine takes, and writes what it returned as `started`;
//! - [`run_stop`] ignores its calldata entirely, as the C does;
//! - [`run_status`] and [`run_results`] copy the JSON the routine hands them
//!   into `json`, then release it — the calldata keeps its own copy.
//!
//! The clamp is the C's, kept as it is: a negative `long long` becomes 0,
//! anything above `UINT32_MAX` becomes `UINT32_MAX`, the rest truncates. The
//! C compares a signed `long long` against `UINT32_MAX`, which promotes both
//! to `long long`, so a value of `UINT32_MAX` itself passes through.
//!
//! Nothing here keeps state, takes a lock or calls into libobs: the calldata
//! and the routines are the caller's [`Host`], and the FFI shim in
//! [`crate::ffi::source_profiler_procs`] is what the proc handler holds.
//!
//! The JSON pointer is non-null. C's only null path is `bmalloc` failing,
//! which aborts (`json_copy` in `source_profiler.rs`), so the port models the
//! routine as always returning a string and the copy never writes a null one.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

use core::ffi::CStr;

/// `UINT32_MAX`, which the C names in its clamp.
pub const UINT32_MAX: i64 = u32::MAX as i64;

/// The `seconds` clamp, `seconds < 0 ? 0 : seconds > UINT32_MAX ? UINT32_MAX
/// : (uint32_t)seconds`.
pub fn clamp_seconds(seconds: i64) -> u32 {
    if seconds < 0 {
        0
    } else if seconds > UINT32_MAX {
        u32::MAX
    } else {
        seconds as u32
    }
}

/// The calldata and routines one handler touches. `Data` is the C
/// `calldata_t`, opaque to the core.
///
/// The names are the C's literals, all NUL-terminated; a missing member reads
/// as the C default (`false`, `0`).
pub trait Host {
    /// `calldata_t`.
    type Data;

    /// The routine's `bmalloc`'d JSON pointer, which [`Host::free_json`]
    /// releases.
    type Json;

    fn bool_in(&self, data: &Self::Data, name: &'static CStr) -> bool;
    fn int_in(&self, data: &Self::Data, name: &'static CStr) -> i64;
    fn set_bool(&self, data: &mut Self::Data, name: &'static CStr, value: bool);
    fn set_string(&self, data: &mut Self::Data, name: &'static CStr, value: &CStr);

    fn run_start(&self, gpu: bool, seconds: u32) -> bool;
    fn run_stop(&self);
    fn run_status_json(&self) -> Self::Json;
    fn run_results_json(&self) -> Self::Json;
    fn json<'a>(&self, json: &'a Self::Json) -> &'a CStr;
    fn free_json(&self, json: Self::Json);
}

/// The calldata name `proc_source_profiler_run_start` reads.
pub const GPU: &CStr = c"gpu";
/// The calldata name `proc_source_profiler_run_start` reads.
pub const SECONDS: &CStr = c"seconds";
/// The calldata name `proc_source_profiler_run_start` writes.
pub const STARTED: &CStr = c"started";
/// The calldata name `proc_source_profiler_run_status` and
/// `proc_source_profiler_run_results` write.
pub const JSON: &CStr = c"json";
/// The calldata name `proc_source_profiler_live_gpu_acquire` and `_release`
/// write (#6900).
pub const CONSUMERS: &CStr = c"consumers";

/// The calldata and live GPU pass-tree routines (#6900). Kept separate from
/// [`Host`] so existing batch-run callers remain unchanged.
pub trait LiveHost {
    type Data;
    type Json;

    fn set_int(&self, data: &mut Self::Data, name: &'static CStr, value: i64);
    fn set_string(&self, data: &mut Self::Data, name: &'static CStr, value: &CStr);
    fn live_gpu_acquire(&self) -> usize;
    fn live_gpu_release(&self) -> usize;
    fn live_gpu_tree_json(&self) -> Self::Json;
    fn json<'a>(&self, json: &'a Self::Json) -> &'a CStr;
    fn free_json(&self, json: Self::Json);
}

/// `proc_source_profiler_live_gpu_acquire`: acquire a live GPU consumer and
/// report the new consumer count.
pub fn live_gpu_acquire<H: LiveHost>(host: &H, data: &mut H::Data) {
    let consumers = i64::try_from(host.live_gpu_acquire()).unwrap_or(i64::MAX);
    host.set_int(data, CONSUMERS, consumers);
}

/// `proc_source_profiler_live_gpu_release`: release a live GPU consumer and
/// report the remaining consumer count.
pub fn live_gpu_release<H: LiveHost>(host: &H, data: &mut H::Data) {
    let consumers = i64::try_from(host.live_gpu_release()).unwrap_or(i64::MAX);
    host.set_int(data, CONSUMERS, consumers);
}

/// `proc_source_profiler_live_gpu_tree`: copy the live GPU pass-tree JSON
/// into `json` and release the routine's buffer.
pub fn live_gpu_tree<H: LiveHost>(host: &H, data: &mut H::Data) {
    let json = host.live_gpu_tree_json();
    host.set_string(data, JSON, host.json(&json));
    host.free_json(json);
}

/// `proc_source_profiler_run_start`: start a run with the requested GPU mode
/// and seconds, and report whether it started.
pub fn run_start<H: Host>(host: &H, data: &mut H::Data) {
    let gpu = host.bool_in(data, GPU);
    let seconds = clamp_seconds(host.int_in(data, SECONDS));
    host.set_bool(data, STARTED, host.run_start(gpu, seconds));
}

/// `proc_source_profiler_run_stop`: stop the run. The C ignores the calldata,
/// so this takes none.
pub fn run_stop<H: Host>(host: &H) {
    host.run_stop();
}

/// `proc_source_profiler_run_status`: copy the run's status JSON out of the
/// routine's block and release the block.
pub fn run_status<H: Host>(host: &H, data: &mut H::Data) {
    let json = host.run_status_json();
    host.set_string(data, JSON, host.json(&json));
    host.free_json(json);
}

/// `proc_source_profiler_run_results`: copy the finished run's results JSON
/// out of the routine's block and release the block.
pub fn run_results<H: Host>(host: &H, data: &mut H::Data) {
    let json = host.run_results_json();
    host.set_string(data, JSON, host.json(&json));
    host.free_json(json);
}

/// The declaration string `obs_init_handlers()` registers
/// `proc_source_profiler_run_start` with.
pub const RUN_START_DECL: &CStr =
    c"void source_profiler_run_start(in bool gpu, in int seconds, out bool started)";
/// The declaration string `obs_init_handlers()` registers
/// `proc_source_profiler_run_stop` with.
pub const RUN_STOP_DECL: &CStr = c"void source_profiler_run_stop()";
/// The declaration string `obs_init_handlers()` registers
/// `proc_source_profiler_run_status` with.
pub const RUN_STATUS_DECL: &CStr = c"void source_profiler_run_status(out string json)";
/// The declaration string `obs_init_handlers()` registers
/// `proc_source_profiler_run_results` with.
pub const RUN_RESULTS_DECL: &CStr = c"void source_profiler_run_results(out string json)";
/// The declaration string for `source_profiler_live_gpu_acquire` (#6900).
pub const LIVE_GPU_ACQUIRE_DECL: &CStr =
    c"void source_profiler_live_gpu_acquire(out int consumers)";
/// The declaration string for `source_profiler_live_gpu_release` (#6900).
pub const LIVE_GPU_RELEASE_DECL: &CStr =
    c"void source_profiler_live_gpu_release(out int consumers)";
/// The declaration string for `source_profiler_live_gpu_tree` (#6900).
pub const LIVE_GPU_TREE_DECL: &CStr = c"void source_profiler_live_gpu_tree(out string json)";
/// The declaration string for `gpu_offload_get_api` (#6894).
pub const GPU_OFFLOAD_GET_API_DECL: &CStr = c"void gpu_offload_get_api(out ptr api)";
/// Calldata key for `gpu_offload_get_api`.
pub const API_PTR: &CStr = c"api";
