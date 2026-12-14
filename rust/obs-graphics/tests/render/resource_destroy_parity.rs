//! The unchanged C destroy bodies and the Rust shims over matching recording
//! fixtures: same context check, log, GPU memory removal and device call.
use obs_c_oracle as _;
use obs_graphics::ffi::resource_destroy as r;
use std::ffi::{CStr, c_char, c_void};

unsafe extern "C" {
    fn oracle_resource_destroy_reset(present: bool);
    fn oracle_resource_destroy_memory() -> u32;
    fn oracle_resource_destroy_memory_pointer() -> usize;
    fn oracle_resource_destroy_calls() -> u32;
    fn oracle_resource_destroy_mask() -> u32;
    fn oracle_resource_destroy_pointer() -> usize;
    fn oracle_resource_destroy_logs() -> u32;
    fn oracle_resource_destroy_level() -> i32;
    fn oracle_resource_destroy_log() -> *const c_char;

    fn oracle_resource_destroy_original_reset(present: bool);
    fn oracle_resource_destroy_original_memory() -> u32;
    fn oracle_resource_destroy_original_memory_pointer() -> usize;
    fn oracle_resource_destroy_original_calls() -> u32;
    fn oracle_resource_destroy_original_mask() -> u32;
    fn oracle_resource_destroy_original_pointer() -> usize;
    fn oracle_resource_destroy_original_logs() -> u32;
    fn oracle_resource_destroy_original_level() -> i32;
    fn oracle_resource_destroy_original_log() -> *const c_char;

    fn oracle_gs_texture_destroy(resource: *mut c_void);
    fn oracle_gs_voltexture_destroy(resource: *mut c_void);
    fn oracle_gs_stagesurface_destroy(resource: *mut c_void);
    fn oracle_gs_zstencil_destroy(resource: *mut c_void);
    fn oracle_gs_swapchain_destroy(resource: *mut c_void);
}

type Destroy = unsafe extern "C" fn(*mut c_void);

#[derive(Debug, PartialEq, Eq)]
struct Record {
    memory: u32,
    memory_pointer: usize,
    calls: u32,
    mask: u32,
    pointer: usize,
    logs: u32,
    level: i32,
    log: String,
}

const KINDS: [(&str, u32, Destroy, Destroy); 5] = [
    (
        "gs_texture_destroy",
        0,
        r::gs_texture_destroy,
        oracle_gs_texture_destroy,
    ),
    (
        "gs_voltexture_destroy",
        1,
        r::gs_voltexture_destroy,
        oracle_gs_voltexture_destroy,
    ),
    (
        "gs_stagesurface_destroy",
        2,
        r::gs_stagesurface_destroy,
        oracle_gs_stagesurface_destroy,
    ),
    (
        "gs_zstencil_destroy",
        3,
        r::gs_zstencil_destroy,
        oracle_gs_zstencil_destroy,
    ),
    (
        "gs_swapchain_destroy",
        4,
        r::gs_swapchain_destroy,
        oracle_gs_swapchain_destroy,
    ),
];

unsafe fn quote(pointer: *const c_char) -> String {
    // SAFETY: every fixture returns its own terminated log buffer.
    unsafe { CStr::from_ptr(pointer).to_string_lossy().into_owned() }
}

unsafe fn original_record() -> Record {
    // SAFETY: one thread-local fixture, read after a single synchronous call.
    unsafe {
        Record {
            memory: oracle_resource_destroy_original_memory(),
            memory_pointer: oracle_resource_destroy_original_memory_pointer(),
            calls: oracle_resource_destroy_original_calls(),
            mask: oracle_resource_destroy_original_mask(),
            pointer: oracle_resource_destroy_original_pointer(),
            logs: oracle_resource_destroy_original_logs(),
            level: oracle_resource_destroy_original_level(),
            log: quote(oracle_resource_destroy_original_log()),
        }
    }
}

unsafe fn rust_record() -> Record {
    // SAFETY: one thread-local fixture, read after a single synchronous call.
    unsafe {
        Record {
            memory: oracle_resource_destroy_memory(),
            memory_pointer: oracle_resource_destroy_memory_pointer(),
            calls: oracle_resource_destroy_calls(),
            mask: oracle_resource_destroy_mask(),
            pointer: oracle_resource_destroy_pointer(),
            logs: oracle_resource_destroy_logs(),
            level: oracle_resource_destroy_level(),
            log: quote(oracle_resource_destroy_log()),
        }
    }
}

unsafe fn run_original(function: Destroy, present: bool, resource: *mut c_void) -> Record {
    // SAFETY: the caller picked a live fixture and a resource for it.
    unsafe {
        oracle_resource_destroy_original_reset(present);
        function(resource);
        original_record()
    }
}

unsafe fn run_rust(function: Destroy, present: bool, resource: *mut c_void) -> Record {
    // SAFETY: the caller picked a live fixture and a resource for it.
    unsafe {
        oracle_resource_destroy_reset(present);
        function(resource);
        rust_record()
    }
}

#[test]
fn every_kind_matches_the_original() {
    let resource = 0x1234_usize as *mut c_void;
    for (name, _bit, rust, original) in KINDS {
        for (present, value) in [
            (false, resource),
            (true, std::ptr::null_mut()),
            (true, resource),
        ] {
            // SAFETY: the fixtures are thread-local and each call resets one.
            let want = unsafe { run_original(original, present, value) };
            // SAFETY: as above.
            let got = unsafe { run_rust(rust, present, value) };
            assert_eq!(got, want, "{name} present={present} value={value:p}");
        }
    }
}

#[test]
fn an_absent_context_logs_its_own_entry_point() {
    let resource = 0x2222_usize as *mut c_void;
    for (name, _bit, rust, _) in KINDS {
        // SAFETY: the fixture is thread-local and each call resets it.
        let got = unsafe { run_rust(rust, false, resource) };
        assert_eq!(got.logs, 1, "{name}");
        assert_eq!(
            got.log,
            format!("{name}: called while not in a graphics context")
        );
        assert_eq!(got.memory, 0, "{name}");
        assert_eq!(got.calls, 0, "{name}");
        assert_eq!(got.mask, 0, "{name}");
    }
}

#[test]
fn a_live_accounted_resource_leaves_memory_before_the_device_call() {
    let resource = 0x3333_usize as *mut c_void;
    for (name, bit, rust, _) in KINDS {
        // SAFETY: the fixture is thread-local and each call resets it.
        let got = unsafe { run_rust(rust, true, resource) };
        let accounted = bit != 4;
        assert_eq!(got.memory, if accounted { 1 } else { 0 }, "{name}");
        assert_eq!(
            got.memory_pointer,
            if accounted { resource as usize } else { 0 }
        );
        assert_eq!(got.calls, 1, "{name}");
        assert_eq!(got.mask, 1 << bit, "{name}");
        assert_eq!(got.pointer, resource as usize, "{name}");
        assert_eq!(got.logs, 0, "{name}");
    }
}
