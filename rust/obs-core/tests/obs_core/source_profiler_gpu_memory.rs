//! Tier 1: GPU memory per plugin and source (#6087). libobs tells the
//! profiler about every GPU resource it makes through `gs_*` (textures,
//! depth and stage surfaces, vertex and index buffers) with its logical
//! size and the source whose callback made it, and about every destroy.
//! The table of live resources runs from startup, so a run sees what
//! existed before it; a run reports each source's live bytes, its peak,
//! and the creates and destroys in the run.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};

use obs_core::source_profiler::{
    GpuMemorySource, GpuMemoryTotal, GpuOwner, Handle, Host, PluginTotal, RangeData, RunResults,
    SourceLabel, SourceProfiler, results_json, texture_bytes, totals_lines,
};

const CAM: Handle = 0x3000;
const OVERLAY: Handle = 0x4000;

const TEX_A: Handle = 0x10;
const TEX_B: Handle = 0x20;
const TEX_C: Handle = 0x30;

const MB: u64 = 1_000_000;
const MS: u64 = 1_000_000;
const QUICK: u64 = MS / 10;

/// A scripted clock and the source labels.
struct Sim {
    times: RefCell<VecDeque<u64>>,
    now: Cell<u64>,
    labels: BTreeMap<Handle, SourceLabel>,
}

impl Sim {
    fn new() -> Self {
        Self {
            times: RefCell::new(VecDeque::new()),
            now: Cell::new(1_000 * MS),
            labels: BTreeMap::from([(
                CAM,
                SourceLabel {
                    name: "Cam".to_owned(),
                    plugin: Some("obs-avip".to_owned()),
                },
            )]),
        }
    }

    fn after(&self, after: u64) {
        let t = self.now.get() + after;
        self.now.set(t);
        self.times.borrow_mut().push_back(t);
    }
}

impl Host for Sim {
    fn now_ns(&self) -> u64 {
        self.times
            .borrow_mut()
            .pop_front()
            .expect("the test scripted every clock read")
    }
    fn enter_graphics(&self) {}
    fn leave_graphics(&self) {}
    fn timer_create(&self) -> Handle {
        0
    }
    fn timer_begin(&self, _: Handle) {}
    fn timer_end(&self, _: Handle) {}
    fn timer_get_data(&self, _: Handle) -> Option<u64> {
        None
    }
    fn timer_destroy(&self, _: Handle) {}
    fn range_create(&self) -> Handle {
        0
    }
    fn range_begin(&self, _: Handle) {}
    fn range_end(&self, _: Handle) {}
    fn range_get_data(&self, _: Handle) -> RangeData {
        RangeData::default()
    }
    fn range_destroy(&self, _: Handle) {}
    fn is_async_video(&self, _: Handle) -> bool {
        false
    }
    fn last_async_ts(&self, _: Handle) -> u64 {
        0
    }
    fn warn_disjoint(&self) {}
    fn collect_scope_begin(&self) {}
    fn collect_scope_end(&self) {}
    fn source_label(&self, source: Handle) -> SourceLabel {
        self.labels.get(&source).cloned().unwrap_or_default()
    }
}

/// One frame: the camera's tick (no render passes), then the collection.
fn frame(p: &SourceProfiler, host: &Sim) {
    p.frame_begin();
    if p.is_enabled() {
        host.after(0);
        host.after(QUICK);
    }
    let start = p.source_tick_start(host);
    p.source_tick_end(CAM, start, host);
    p.render_begin(host);
    p.render_end(host);
    p.frame_collect(host);
}

/// A profiler at 60 fps, no run yet.
fn profiler(host: &Sim) -> SourceProfiler {
    let p = SourceProfiler::new();
    p.reset_video(60, 1, host);
    p
}

/// A profiler at 60 fps with a run started.
fn run(host: &Sim) -> SourceProfiler {
    let p = profiler(host);
    assert!(p.run_start(false, 0, host));
    p
}

const fn cam() -> GpuOwner<'static> {
    GpuOwner {
        source: CAM,
        name: "Cam",
        plugin: Some("obs-avip"),
    }
}

const fn overlay() -> GpuOwner<'static> {
    GpuOwner {
        source: OVERLAY,
        name: "Overlay",
        plugin: Some("obs-avip"),
    }
}

const fn memory(
    bytes: u64,
    peak_bytes: u64,
    resources: u64,
    creates: u64,
    destroys: u64,
) -> GpuMemoryTotal {
    GpuMemoryTotal {
        bytes,
        peak_bytes,
        resources,
        creates,
        destroys,
    }
}

fn row(name: &str, memory: GpuMemoryTotal, removed: bool) -> GpuMemorySource {
    GpuMemorySource {
        name: name.to_owned(),
        plugin: "obs-avip".to_owned(),
        memory,
        removed,
    }
}

fn plugin<'a>(plugins: &'a [PluginTotal], name: &str) -> &'a PluginTotal {
    plugins
        .iter()
        .find(|p| p.plugin == name)
        .unwrap_or_else(|| panic!("{name} is in the plugins"))
}

#[test]
fn a_texture_is_its_pixels_over_its_mip_levels() {
    // 1080p RGBA, one level.
    assert_eq!(texture_bytes(1920, 1080, 1, 32, 1), 1920 * 1080 * 4);
    // 4x4, 2x2 and 1x1.
    assert_eq!(texture_bytes(4, 4, 1, 32, 3), 64 + 16 + 4);
    // Each side halves to at least 1 pixel: 5x3, 2x1, 1x1.
    assert_eq!(texture_bytes(5, 3, 1, 32, 3), 60 + 8 + 4);
    // Levels 0 counts as 1.
    assert_eq!(texture_bytes(8, 8, 1, 32, 0), 256);
    // A level rounds up to whole bytes: DXT1 is 4 bits per pixel.
    assert_eq!(texture_bytes(1, 1, 1, 4, 1), 1);
    assert_eq!(texture_bytes(4, 4, 1, 4, 1), 8);
    // A cube is 6 layers; mip levels do not halve the layers.
    assert_eq!(texture_bytes(256, 256, 6, 32, 1), 256 * 256 * 4 * 6);
    assert_eq!(texture_bytes(2, 2, 6, 32, 2), (16 + 4) * 6);
    // No overflow.
    assert_eq!(
        texture_bytes(u32::MAX, u32::MAX, u32::MAX, 128, 1),
        u64::MAX
    );
    assert_eq!(texture_bytes(0, 0, 1, 32, 1), 0);
}

#[test]
fn a_run_counts_a_sources_resources() {
    let host = Sim::new();
    let p = run(&host);
    p.gpu_create(TEX_A, Some(cam()), 8 * MB);
    p.gpu_create(TEX_B, Some(cam()), 2 * MB);
    p.gpu_destroy(TEX_B);

    let results = p.run_results();
    let expected = memory(8 * MB, 10 * MB, 1, 2, 1);
    assert_eq!(results.gpu_memory, vec![row("Cam", expected, false)]);
    assert_eq!(
        plugin(&results.plugins, "obs-avip").gpu_memory,
        Some(expected)
    );
}

#[test]
fn resources_made_before_the_run_count_from_its_start() {
    let host = Sim::new();
    let p = profiler(&host);
    p.gpu_create(TEX_A, Some(cam()), 8 * MB);
    p.gpu_create(TEX_B, Some(cam()), 2 * MB);
    p.gpu_destroy(TEX_B);
    assert!(p.run_start(false, 0, &host));

    let results = p.run_results();
    assert_eq!(
        results.gpu_memory,
        vec![row("Cam", memory(8 * MB, 8 * MB, 1, 0, 0), false)],
        "live at the start, no calls in the run"
    );
}

#[test]
fn libobs_own_resources_go_to_core() {
    let host = Sim::new();
    let p = run(&host);
    p.gpu_create(TEX_A, None, 4 * MB);

    let results = p.run_results();
    assert!(results.gpu_memory.is_empty(), "core has no source rows");
    assert_eq!(
        plugin(&results.plugins, "core").gpu_memory,
        Some(memory(4 * MB, 4 * MB, 1, 1, 0))
    );
}

#[test]
fn the_plugin_peak_is_its_highest_sum() {
    let host = Sim::new();
    let p = run(&host);
    p.gpu_create(TEX_A, Some(cam()), 6 * MB);
    p.gpu_destroy(TEX_A);
    p.gpu_create(TEX_B, Some(overlay()), 5 * MB);

    let results = p.run_results();
    assert_eq!(
        results.gpu_memory,
        vec![
            row("Cam", memory(0, 6 * MB, 0, 1, 1), false),
            row("Overlay", memory(5 * MB, 5 * MB, 1, 1, 0), false),
        ],
        "highest peak first"
    );
    assert_eq!(
        plugin(&results.plugins, "obs-avip").gpu_memory,
        Some(memory(5 * MB, 6 * MB, 1, 2, 1)),
        "6 MB at most at once, not 11"
    );
}

#[test]
fn a_removed_source_keeps_its_leaked_resources() {
    let host = Sim::new();
    let p = run(&host);
    p.gpu_create(TEX_A, Some(cam()), 3 * MB);
    p.gpu_create(TEX_B, Some(cam()), MB);
    p.gpu_owner_gone(CAM);
    // A new source at the freed address is a new owner.
    let again = GpuOwner {
        source: CAM,
        name: "Cam 2",
        plugin: Some("obs-avip"),
    };
    p.gpu_create(TEX_C, Some(again), 2 * MB);
    // A late destroy goes to the owner at create.
    p.gpu_destroy(TEX_B);

    let results = p.run_results();
    assert_eq!(
        results.gpu_memory,
        vec![
            row("Cam", memory(3 * MB, 4 * MB, 1, 2, 1), true),
            row("Cam 2", memory(2 * MB, 2 * MB, 1, 1, 0), false),
        ]
    );
}

#[test]
fn a_resource_made_again_replaces_the_old_one() {
    let host = Sim::new();
    let p = run(&host);
    p.gpu_create(TEX_A, Some(cam()), 4 * MB);
    p.gpu_create(TEX_A, Some(cam()), MB);

    assert_eq!(
        p.run_results().gpu_memory,
        vec![row("Cam", memory(MB, 4 * MB, 1, 2, 1), false)],
        "the missed destroy counts before the new create"
    );
}

#[test]
fn an_unknown_destroy_is_ignored() {
    let host = Sim::new();
    let p = run(&host);
    p.gpu_destroy(TEX_A);
    p.gpu_owner_gone(OVERLAY);

    let results = p.run_results();
    assert!(results.gpu_memory.is_empty());
    assert!(results.plugins.iter().all(|t| t.gpu_memory.is_none()));
}

#[test]
fn the_results_stop_with_the_run() {
    let host = Sim::new();
    let p = run(&host);
    p.gpu_create(TEX_A, Some(cam()), 2 * MB);
    p.run_stop(&host);
    p.gpu_create(TEX_B, Some(cam()), 3 * MB);
    p.gpu_destroy(TEX_A);

    assert_eq!(
        p.run_results().gpu_memory,
        vec![row("Cam", memory(2 * MB, 2 * MB, 1, 1, 0), false)],
        "the values at the run's end"
    );
}

#[test]
fn the_json_has_the_gpu_memory_rows_and_plugin_fields() {
    let host = Sim::new();
    let p = run(&host);
    frame(&p, &host);
    p.gpu_create(TEX_A, Some(cam()), 8 * MB);
    p.gpu_create(TEX_B, Some(cam()), 2 * MB);
    p.gpu_destroy(TEX_B);
    frame(&p, &host);

    let json = results_json(&p.run_results());
    assert!(
        json.contains(
            r#""gpu_mem_bytes":8000000,"gpu_mem_peak_bytes":10000000,"gpu_mem_resources":1,"gpu_mem_creates":2,"gpu_mem_destroys":1"#
        ),
        "plugin fields: {json}"
    );
    assert!(
        json.contains(
            r#""gpu_memory":[{"name":"Cam","plugin":"obs-avip","bytes":8000000,"peak_bytes":10000000,"resources":1,"creates":2,"destroys":1,"removed":false}]"#
        ),
        "the list: {json}"
    );
}

#[test]
fn the_gpu_memory_list_comes_after_the_settings() {
    let results = RunResults {
        frames: 1,
        gpu_memory: vec![row("Cam", memory(MB, MB, 1, 1, 0), false)],
        ..RunResults::default()
    };
    let json = results_json(&results);
    let settings = json.find("\"settings\"");
    let gpu = json.find("\"gpu_memory\"").expect("a gpu_memory list");
    if let Some(settings) = settings {
        assert!(settings < gpu, "{json}");
    }
}

#[test]
fn a_run_without_gpu_resources_has_no_list() {
    let host = Sim::new();
    let p = run(&host);
    frame(&p, &host);
    frame(&p, &host);

    let json = results_json(&p.run_results());
    assert!(!json.contains("gpu_mem"), "{json}");
    assert!(!json.contains("gpu_memory"), "{json}");
}

#[test]
fn the_session_totals_keep_the_peak_and_the_live_source_resources() {
    let host = Sim::new();
    let p = run(&host);
    frame(&p, &host);
    p.gpu_create(TEX_A, Some(cam()), 3 * MB);
    p.gpu_create(TEX_B, Some(cam()), MB);
    p.gpu_destroy(TEX_B);
    p.gpu_create(TEX_C, None, 2 * MB);
    frame(&p, &host);

    let (_, totals) = p.plugin_totals();
    assert_eq!(
        plugin(&totals, "obs-avip").gpu_memory,
        Some(memory(3 * MB, 4 * MB, 1, 2, 1))
    );
    assert_eq!(
        plugin(&totals, "core").gpu_memory.map(|m| m.peak_bytes),
        Some(2 * MB)
    );
}

#[test]
fn the_totals_block_names_the_peak_and_what_was_not_freed() {
    let leaked = PluginTotal {
        plugin: "obs-avip".to_owned(),
        gpu_memory: Some(memory(3_500_000, 4_500_000, 1, 2, 1)),
        ..PluginTotal::default()
    };
    let freed = PluginTotal {
        plugin: "obs-browser".to_owned(),
        gpu_memory: Some(memory(0, 2_000_000, 0, 3, 3)),
        ..PluginTotal::default()
    };
    let two = PluginTotal {
        plugin: "obs-text".to_owned(),
        gpu_memory: Some(memory(1_234_567, 1_234_567, 2, 2, 0)),
        ..PluginTotal::default()
    };
    let core = PluginTotal {
        plugin: "core".to_owned(),
        gpu_memory: Some(memory(9 * MB, 9 * MB, 4, 4, 0)),
        ..PluginTotal::default()
    };
    let lines = totals_lines(10, &[leaked, freed, two, core]);
    let line = |plugin: &str| {
        lines
            .iter()
            .find(|l| l.starts_with(&format!("  {plugin}:")))
            .unwrap_or_else(|| panic!("a line for {plugin}: {lines:?}"))
    };
    assert!(
        line("obs-avip").ends_with(", gpu memory: peak 4.50 MB, 1 resource (3.50 MB) not freed"),
        "{lines:?}"
    );
    assert!(
        line("obs-browser").ends_with(", gpu memory: peak 2.00 MB"),
        "{lines:?}"
    );
    assert!(
        line("obs-text").ends_with(", gpu memory: peak 1.23 MB, 2 resources (1.23 MB) not freed"),
        "{lines:?}"
    );
    assert!(
        line("core").ends_with(", gpu memory: peak 9.00 MB"),
        "core's resources are freed later in shutdown: {lines:?}"
    );
}

#[test]
fn gpu_memory_steady_state_known_owner_zero_allocs() {
    let host = Sim::new();
    let p = SourceProfiler::new();
    // Keep one resource live so the resources BTreeMap root stays allocated
    // and `cam()` is already registered in `by_source` / plugin tables.
    p.gpu_create(TEX_A, Some(cam()), MB);
    p.gpu_create(TEX_B, Some(cam()), MB);
    p.gpu_destroy(TEX_B);

    let allocs = crate::obs_core::alloc_count::allocs_during(|| {
        for _ in 0..1_000 {
            p.gpu_create(TEX_B, Some(cam()), MB);
            p.gpu_destroy(TEX_B);
        }
    });
    assert_eq!(
        allocs, 0,
        "steady-state gpu_create/gpu_destroy for a known owner must perform 0 heap allocations, got {allocs}"
    );
    p.gpu_destroy(TEX_A);
    p.free(&host);
}

#[test]
fn ffi_gpu_create_known_owner_zero_allocs() {
    use obs_core::ffi::source_profiler::{
        source_profiler_gpu_create, source_profiler_gpu_destroy, source_profiler_gpu_owner_gone,
    };

    let owner_ptr = 0xDEAD_7446usize as *const std::ffi::c_void;
    let keep_res = 0xBEEF_0001usize as *const std::ffi::c_void;
    let temp_res = 0xBEEF_0002usize as *const std::ffi::c_void;
    let name = c"Cam";
    let plugin = c"obs-avip";

    // SAFETY: valid static NUL-terminated strings; pointers are only opaque keys.
    unsafe {
        source_profiler_gpu_create(keep_res, owner_ptr, name.as_ptr(), plugin.as_ptr(), MB);
        source_profiler_gpu_create(temp_res, owner_ptr, name.as_ptr(), plugin.as_ptr(), MB);
        source_profiler_gpu_destroy(temp_res);
    }

    let allocs = crate::obs_core::alloc_count::allocs_during(|| {
        for _ in 0..100 {
            // SAFETY: valid static NUL-terminated strings; pointers are only opaque keys.
            unsafe {
                source_profiler_gpu_create(temp_res, owner_ptr, name.as_ptr(), plugin.as_ptr(), MB);
            }
            source_profiler_gpu_destroy(temp_res);
        }
    });
    source_profiler_gpu_destroy(keep_res);
    source_profiler_gpu_owner_gone(owner_ptr);

    assert_eq!(
        allocs, 0,
        "FFI source_profiler_gpu_create/destroy for a known owner must perform 0 heap allocations, got {allocs}"
    );
}
