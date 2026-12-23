//! Tier 1 tests for Step 5 (#6900 / #6893): live hierarchical GPU pass tree,
//! filter-chain normalization (`Source -> Filter`), synthetic pipeline stage
//! scopes, pooled 4-frame timer ring with zero steady-state allocations,
//! non-blocking skip on unready GPU queries, ref-counted live-consumer
//! independence from batch `Run`s, parallel Hardware Encode lane, and #6894
//! multi-adapter + `CrossAdapterTransfer` lane schema.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{CStr, CString};

use obs_core::source_profiler::{
    EncoderSample, GpuOwner, Handle, Host, RangeData, SourceLabel, SourceProfiler,
};
use obs_core::source_profiler_live::{
    CrossAdapterTransferStats, LIVE_EMA_WINDOW, LIVE_FRAME_BUFFER_SIZE, LaneKind, LiveGpuPassNode,
    LiveSourceKind, PassKind, live_gpu_tree_json, normalize_filter_chains,
};
use obs_core::source_profiler_procs::{self, CONSUMERS, JSON, LiveHost};

use super::alloc_count::allocs_during;

struct LiveTestHost {
    now: Cell<u64>,
    next_handle: Cell<Handle>,
    graphics_depth: Cell<i32>,
    timer_creates: Cell<usize>,
    timer_destroys: Cell<usize>,
    range_creates: Cell<usize>,
    range_destroys: Cell<usize>,
    live_timers: RefCell<BTreeSet<Handle>>,
    live_ranges: RefCell<BTreeSet<Handle>>,
    leaked_outside_ctx: RefCell<Vec<Handle>>,
    /// Per-timer ticks to return on `timer_get_data` (None = unready).
    timer_values: RefCell<BTreeMap<Handle, Option<u64>>>,
    /// Queue of tick values assigned on each `timer_begin` call.
    begin_ticks: RefCell<Vec<Option<u64>>>,
    /// Optional override for `range_try_get_data` (`Some(None)` = unready).
    range_override: RefCell<Option<Option<RangeData>>>,
    labels: RefCell<BTreeMap<Handle, SourceLabel>>,
    kinds: RefCell<BTreeMap<Handle, LiveSourceKind>>,
    adapter_id: RefCell<Option<String>>,
    encoders: RefCell<Vec<EncoderSample>>,
}

impl LiveTestHost {
    fn new() -> Self {
        Self {
            now: Cell::new(1_000),
            next_handle: Cell::new(0x1000),
            graphics_depth: Cell::new(0),
            timer_creates: Cell::new(0),
            timer_destroys: Cell::new(0),
            range_creates: Cell::new(0),
            range_destroys: Cell::new(0),
            live_timers: RefCell::new(BTreeSet::new()),
            live_ranges: RefCell::new(BTreeSet::new()),
            leaked_outside_ctx: RefCell::new(Vec::new()),
            timer_values: RefCell::new(BTreeMap::new()),
            begin_ticks: RefCell::new(Vec::new()),
            range_override: RefCell::new(None),
            labels: RefCell::new(BTreeMap::new()),
            kinds: RefCell::new(BTreeMap::new()),
            adapter_id: RefCell::new(Some("pci:0000:01:00.0".to_owned())),
            encoders: RefCell::new(Vec::new()),
        }
    }

    fn alloc(&self) -> Handle {
        let h = self.next_handle.get();
        self.next_handle.set(h + 0x10);
        h
    }

    fn register_source(
        &self,
        handle: Handle,
        name: &str,
        plugin: Option<&str>,
        kind: LiveSourceKind,
    ) {
        self.labels.borrow_mut().insert(
            handle,
            SourceLabel {
                name: name.to_owned(),
                plugin: plugin.map(str::to_owned),
            },
        );
        self.kinds.borrow_mut().insert(handle, kind);
    }

    fn queue_ticks(&self, ticks: &[Option<u64>]) {
        // Stored reversed so pop() yields in FIFO order.
        let mut q = self.begin_ticks.borrow_mut();
        for &t in ticks.iter().rev() {
            q.push(t);
        }
    }
}

impl Host for LiveTestHost {
    fn now_ns(&self) -> u64 {
        let t = self.now.get() + 100;
        self.now.set(t);
        t
    }

    fn enter_graphics(&self) {
        self.graphics_depth.set(self.graphics_depth.get() + 1);
    }

    fn leave_graphics(&self) {
        self.graphics_depth.set(self.graphics_depth.get() - 1);
    }

    fn timer_create(&self) -> Handle {
        assert!(
            self.graphics_depth.get() > 0,
            "timer_create called outside graphics context"
        );
        let h = self.alloc();
        self.timer_creates.set(self.timer_creates.get() + 1);
        self.live_timers.borrow_mut().insert(h);
        h
    }

    fn timer_begin(&self, timer: Handle) {
        let val = self.begin_ticks.borrow_mut().pop().unwrap_or(Some(100_000));
        self.timer_values.borrow_mut().insert(timer, val);
    }

    fn timer_end(&self, _: Handle) {}

    fn timer_get_data(&self, timer: Handle) -> Option<u64> {
        self.timer_values.borrow().get(&timer).copied().flatten()
    }

    fn timer_destroy(&self, timer: Handle) {
        if self.graphics_depth.get() == 0 {
            self.leaked_outside_ctx.borrow_mut().push(timer);
            return;
        }
        assert!(
            self.live_timers.borrow_mut().remove(&timer),
            "timer destroyed twice"
        );
        self.timer_destroys.set(self.timer_destroys.get() + 1);
    }

    fn range_create(&self) -> Handle {
        assert!(
            self.graphics_depth.get() > 0,
            "range_create called outside graphics context"
        );
        let h = self.alloc();
        self.range_creates.set(self.range_creates.get() + 1);
        self.live_ranges.borrow_mut().insert(h);
        h
    }

    fn range_begin(&self, _: Handle) {}
    fn range_end(&self, _: Handle) {}

    fn range_get_data(&self, _: Handle) -> RangeData {
        RangeData {
            disjoint: false,
            frequency: 1_000_000_000,
        }
    }

    fn range_try_get_data(&self, range: Handle) -> Option<RangeData> {
        if let Some(ov) = *self.range_override.borrow() {
            return ov;
        }
        Some(self.range_get_data(range))
    }

    fn range_destroy(&self, range: Handle) {
        if self.graphics_depth.get() == 0 {
            self.leaked_outside_ctx.borrow_mut().push(range);
            return;
        }
        assert!(
            self.live_ranges.borrow_mut().remove(&range),
            "range destroyed twice"
        );
        self.range_destroys.set(self.range_destroys.get() + 1);
    }

    fn is_async_video(&self, _: Handle) -> bool {
        false
    }

    fn last_async_ts(&self, _: Handle) -> u64 {
        0
    }

    fn encoders(&self, out: &mut Vec<EncoderSample>) {
        out.clear();
        out.extend(self.encoders.borrow().iter().cloned());
    }

    fn warn_disjoint(&self) {}
    fn collect_scope_begin(&self) {}
    fn collect_scope_end(&self) {}

    fn source_label(&self, source: Handle) -> SourceLabel {
        self.labels
            .borrow()
            .get(&source)
            .cloned()
            .unwrap_or_default()
    }

    fn source_kind(&self, source: Handle) -> LiveSourceKind {
        self.kinds
            .borrow()
            .get(&source)
            .copied()
            .unwrap_or(LiveSourceKind::Input)
    }

    fn active_adapter_id(&self) -> Option<String> {
        self.adapter_id.borrow().clone()
    }
}

fn render_one_frame_with_filters(
    p: &SourceProfiler,
    host: &LiveTestHost,
    scene: Handle,
    filter_outer: Handle,
    filter_inner: Handle,
    webcam: Handle,
    preview_src: Handle,
) {
    p.frame_begin();
    host.enter_graphics();
    p.render_begin(host);

    // Stage 1: CanvasComposite -> Scene -> FilterOuter -> FilterInner -> Webcam
    p.stage_begin(PassKind::CanvasComposite, host);
    let s_scene = p.source_render_begin(host);
    let s_f2 = p.source_render_begin(host);
    let s_f1 = p.source_render_begin(host);
    let s_cam = p.source_render_begin(host);
    if let Some((st, tm)) = s_cam {
        p.source_render_end(webcam, st, tm, host);
    }
    if let Some((st, tm)) = s_f1 {
        p.source_render_end(filter_inner, st, tm, host);
    }
    if let Some((st, tm)) = s_f2 {
        p.source_render_end(filter_outer, st, tm, host);
    }
    if let Some((st, tm)) = s_scene {
        p.source_render_end(scene, st, tm, host);
    }
    p.stage_end(host);

    // Stage 2: OutputScale
    p.stage_begin(PassKind::OutputScale, host);
    p.stage_end(host);

    // Stage 3: ColorConvert
    p.stage_begin(PassKind::ColorConvert, host);
    p.stage_end(host);

    // Stage 4: DisplayRender -> preview source (separated from canvas)
    p.stage_begin(PassKind::DisplayRender, host);
    if let Some((st, tm)) = p.source_render_begin(host) {
        p.source_render_end(preview_src, st, tm, host);
    }
    p.stage_end(host);

    p.render_end(host);
    host.leave_graphics();
    p.frame_collect(host);
}

#[test]
fn zero_overhead_when_collapsed_no_timers_created() {
    let host = LiveTestHost::new();
    let p = SourceProfiler::new();
    p.reset_video(60, 1, &host);

    assert_eq!(p.live_gpu_consumers(), 0);
    assert!(!p.is_live_gpu_active());

    for _ in 0..8 {
        render_one_frame_with_filters(&p, &host, 1, 2, 3, 4, 5);
    }

    assert_eq!(host.timer_creates.get(), 0);
    assert_eq!(host.range_creates.get(), 0);
    assert!(!p.live_gpu_tree().active);
    assert!(p.live_gpu_tree().passes.is_empty());
}

const SCENE_H: Handle = 10;
const FILTER_OUTER_H: Handle = 20;
const FILTER_INNER_H: Handle = 21;
const WEBCAM_H: Handle = 30;
const PREVIEW_H: Handle = 40;

fn setup_filtered_scene() -> (LiveTestHost, SourceProfiler) {
    let host = LiveTestHost::new();
    let p = SourceProfiler::new();
    p.reset_video(60, 1, &host);

    host.register_source(SCENE_H, "Main Scene", None, LiveSourceKind::Scene);
    host.register_source(
        FILTER_OUTER_H,
        "Blur",
        Some("obs-filters"),
        LiveSourceKind::Filter,
    );
    host.register_source(
        FILTER_INNER_H,
        "Color Correction",
        Some("obs-filters"),
        LiveSourceKind::Filter,
    );
    host.register_source(WEBCAM_H, "Webcam", Some("v4l2"), LiveSourceKind::Input);
    host.register_source(PREVIEW_H, "Preview Quad", None, LiveSourceKind::Input);

    p.gpu_create(
        0xAA01,
        Some(GpuOwner {
            source: WEBCAM_H,
            name: "Webcam",
            plugin: Some("v4l2"),
        }),
        8_294_400,
    );
    p.gpu_create(
        0xAA02,
        Some(GpuOwner {
            source: WEBCAM_H,
            name: "Webcam",
            plugin: Some("v4l2"),
        }),
        2_073_600,
    );
    p.gpu_create(
        0xAA03,
        Some(GpuOwner {
            source: FILTER_INNER_H,
            name: "Color Correction",
            plugin: Some("obs-filters"),
        }),
        1_048_576,
    );

    assert_eq!(p.live_gpu_acquire(), 1);
    for _ in 0..LIVE_FRAME_BUFFER_SIZE {
        host.queue_ticks(&[
            Some(4_000_000),
            Some(3_500_000),
            Some(3_000_000),
            Some(2_000_000),
            Some(1_500_000),
            Some(600_000),
            Some(400_000),
            Some(500_000),
            Some(300_000),
        ]);
        render_one_frame_with_filters(
            &p,
            &host,
            SCENE_H,
            FILTER_OUTER_H,
            FILTER_INNER_H,
            WEBCAM_H,
            PREVIEW_H,
        );
    }
    (host, p)
}

#[test]
fn preserves_synthetic_stages_and_normalizes_filter_chain() {
    let (_host, p) = setup_filtered_scene();
    let snap = p.live_gpu_tree();

    assert!(snap.active);
    assert_eq!(snap.consumers, 1);
    assert_eq!(snap.frame_index, 1);
    assert_eq!(snap.skipped_frames, 0);
    assert_eq!(snap.frame_budget_ns, 16_666_666);
    assert_eq!(snap.adapter_id.as_deref(), Some("pci:0000:01:00.0"));
    assert_eq!(snap.passes.len(), 4);

    assert_eq!(snap.passes[0].kind, PassKind::CanvasComposite);
    assert_eq!(snap.passes[0].total_ns, 4_000_000);
    assert_eq!(snap.passes[0].self_ns, 500_000);
    assert_eq!(snap.passes[1].kind, PassKind::OutputScale);
    assert_eq!(snap.passes[2].kind, PassKind::ColorConvert);
    assert_eq!(snap.passes[3].kind, PassKind::DisplayRender);
    assert_eq!(snap.passes[3].self_ns, 200_000);
    assert_eq!(snap.passes[3].children[0].name, "Preview Quad");
}

#[test]
fn normalizes_filters_and_attaches_live_gpu_memory() {
    let (_host, p) = setup_filtered_scene();
    let snap = p.live_gpu_tree();

    let scene_node = &snap.passes[0].children[0];
    assert_eq!(scene_node.kind, PassKind::Scene);
    assert_eq!(scene_node.name, "Main Scene");
    assert_eq!(scene_node.self_ns, 500_000);

    let cam_node = &scene_node.children[0];
    assert_eq!(cam_node.kind, PassKind::Source);
    assert_eq!(cam_node.name, "Webcam");
    assert_eq!(cam_node.total_ns, 3_000_000);
    assert_eq!(cam_node.self_ns, 1_500_000);
    assert_eq!(cam_node.gpu_memory_bytes, 10_368_000);
    assert_eq!(cam_node.gpu_resources, 2);

    assert_eq!(cam_node.children.len(), 2);
    assert_eq!(cam_node.children[0].kind, PassKind::Filter);
    assert_eq!(cam_node.children[0].name, "Color Correction");
    assert_eq!(cam_node.children[0].total_ns, 500_000);
    assert_eq!(cam_node.children[0].self_ns, 500_000);
    assert_eq!(cam_node.children[0].gpu_memory_bytes, 1_048_576);
    assert_eq!(cam_node.children[0].gpu_resources, 1);

    assert_eq!(cam_node.children[1].kind, PassKind::Filter);
    assert_eq!(cam_node.children[1].name, "Blur");
    assert_eq!(cam_node.children[1].total_ns, 1_000_000);
    assert_eq!(cam_node.children[1].self_ns, 1_000_000);
}

#[test]
fn pooled_four_frame_ring_creates_zero_timers_on_steady_state_and_frees_on_release() {
    let host = LiveTestHost::new();
    let p = SourceProfiler::new();
    p.reset_video(60, 1, &host);
    host.register_source(1, "Game", Some("win-capture"), LiveSourceKind::Input);

    p.live_gpu_acquire();

    // Warm up all 4 slots (2 passes per frame: CanvasComposite + Game).
    for _ in 0..LIVE_FRAME_BUFFER_SIZE {
        p.frame_begin();
        host.enter_graphics();
        p.render_begin(&host);
        p.stage_begin(PassKind::CanvasComposite, &host);
        if let Some((st, tm)) = p.source_render_begin(&host) {
            p.source_render_end(1, st, tm, &host);
        }
        p.stage_end(&host);
        p.render_end(&host);
        host.leave_graphics();
        p.frame_collect(&host);
    }

    let creates_after_warmup = host.timer_creates.get();
    let ranges_after_warmup = host.range_creates.get();
    assert_eq!(creates_after_warmup, LIVE_FRAME_BUFFER_SIZE * 2);
    assert_eq!(ranges_after_warmup, LIVE_FRAME_BUFFER_SIZE);

    // Run 60 steady-state frames: MUST NOT create or destroy a single timer!
    for _ in 0..60 {
        p.frame_begin();
        host.enter_graphics();
        p.render_begin(&host);
        p.stage_begin(PassKind::CanvasComposite, &host);
        if let Some((st, tm)) = p.source_render_begin(&host) {
            p.source_render_end(1, st, tm, &host);
        }
        p.stage_end(&host);
        p.render_end(&host);
        host.leave_graphics();
        p.frame_collect(&host);
    }

    assert_eq!(host.timer_creates.get(), creates_after_warmup);
    assert_eq!(host.range_creates.get(), ranges_after_warmup);
    assert_eq!(host.timer_destroys.get(), 0);

    // Releasing the last consumer destroys every pooled timer/range inside graphics context.
    assert_eq!(p.live_gpu_release(), 0);
    p.frame_collect(&host);

    assert!(!p.is_live_gpu_active());
    assert_eq!(host.live_timers.borrow().len(), 0);
    assert_eq!(host.live_ranges.borrow().len(), 0);
    assert!(host.leaked_outside_ctx.borrow().is_empty());
}

#[test]
fn skips_unready_and_disjoint_frames_without_blocking_or_panicking() {
    let host = LiveTestHost::new();
    let p = SourceProfiler::new();
    p.reset_video(60, 1, &host);
    host.register_source(1, "Camera", None, LiveSourceKind::Input);

    p.live_gpu_acquire();

    // Warm up 4 valid frames so snapshot has frame_index == 1.
    for _ in 0..LIVE_FRAME_BUFFER_SIZE {
        host.queue_ticks(&[Some(2_000_000), Some(1_000_000)]);
        p.frame_begin();
        host.enter_graphics();
        p.render_begin(&host);
        p.stage_begin(PassKind::CanvasComposite, &host);
        if let Some((st, tm)) = p.source_render_begin(&host) {
            p.source_render_end(1, st, tm, &host);
        }
        p.stage_end(&host);
        p.render_end(&host);
        host.leave_graphics();
        p.frame_collect(&host);
    }
    assert_eq!(p.live_gpu_tree().frame_index, 1);
    assert_eq!(p.live_gpu_tree().skipped_frames, 0);

    // Frame 5: timer_get_data returns None on the pass queued 3 frames ago -> skip!
    host.queue_ticks(&[Some(2_000_000), None]);
    for _ in 0..LIVE_FRAME_BUFFER_SIZE {
        p.frame_begin();
        host.enter_graphics();
        p.render_begin(&host);
        p.stage_begin(PassKind::CanvasComposite, &host);
        if let Some((st, tm)) = p.source_render_begin(&host) {
            p.source_render_end(1, st, tm, &host);
        }
        p.stage_end(&host);
        p.render_end(&host);
        host.leave_graphics();
        p.frame_collect(&host);
    }
    let after_unready = p.live_gpu_tree();
    assert!(after_unready.skipped_frames >= 1);
    // Last valid tree is preserved rather than cleared to empty.
    assert!(!after_unready.passes.is_empty());

    // Range reports None (D3D11_ASYNC_GETDATA_DONOTFLUSH not ready) -> skip cleanly!
    let prev_skipped = after_unready.skipped_frames;
    *host.range_override.borrow_mut() = Some(None);
    p.frame_begin();
    host.enter_graphics();
    p.render_begin(&host);
    p.stage_begin(PassKind::CanvasComposite, &host);
    p.stage_end(&host);
    p.render_end(&host);
    host.leave_graphics();
    p.frame_collect(&host);
    assert_eq!(p.live_gpu_tree().skipped_frames, prev_skipped + 1);
}

#[test]
fn live_consumer_is_independent_of_batch_runs_and_guards_underflow() {
    let host = LiveTestHost::new();
    let p = SourceProfiler::new();
    p.reset_video(60, 1, &host);
    host.register_source(1, "Game", None, LiveSourceKind::Input);

    // Underflow guard.
    assert_eq!(p.live_gpu_release(), 0);
    assert_eq!(p.live_gpu_consumers(), 0);

    // Start a batch GPU run AND acquire two live consumers.
    assert!(p.run_start(true, 10, &host));
    assert_eq!(p.live_gpu_acquire(), 1);
    assert_eq!(p.live_gpu_acquire(), 2);

    for _ in 0..LIVE_FRAME_BUFFER_SIZE {
        p.frame_begin();
        let tick = p.source_tick_start(&host);
        p.source_tick_end(1, tick, &host);
        host.enter_graphics();
        p.render_begin(&host);
        p.stage_begin(PassKind::CanvasComposite, &host);
        if let Some((st, tm)) = p.source_render_begin(&host) {
            p.source_render_end(1, st, tm, &host);
        }
        p.stage_end(&host);
        p.render_end(&host);
        host.leave_graphics();
        p.frame_collect(&host);
    }

    assert!(p.run_status().active);
    assert!(p.is_live_gpu_active());

    // Release first live consumer -> still 1 active.
    assert_eq!(p.live_gpu_release(), 1);
    p.frame_collect(&host);
    assert!(p.is_live_gpu_active());

    // Release second live consumer -> live shuts down, batch run stays ACTIVE!
    assert_eq!(p.live_gpu_release(), 0);
    p.frame_begin();
    p.frame_collect(&host);
    assert!(!p.is_live_gpu_active());
    assert!(p.run_status().active);
    assert!(p.is_gpu_enabled());

    // Re-acquire live consumer and stop the batch run -> live stays ACTIVE!
    assert_eq!(p.live_gpu_acquire(), 1);
    p.frame_begin();
    p.run_stop(&host);
    p.frame_collect(&host);
    assert!(!p.run_status().active);
    assert!(!p.is_enabled());
    assert!(p.is_live_gpu_active());
}

#[test]
fn serializes_parallel_encode_lane_and_cross_adapter_transfer_schema() {
    let host = LiveTestHost::new();
    let p = SourceProfiler::new();
    p.reset_video(60, 1, &host);
    host.register_source(1, "Capture", None, LiveSourceKind::Input);

    *host.encoders.borrow_mut() = vec![
        EncoderSample {
            serial: 1,
            name: "NVENC H.264".to_owned(),
            plugin: Some("obs-ffmpeg".to_owned()),
            video: true,
            ns: 1_000_000,
            calls: 1,
            max_ns: 1_000_000,
        },
        EncoderSample {
            serial: 2,
            name: "AAC Audio".to_owned(),
            plugin: Some("obs-ffmpeg".to_owned()),
            video: false,
            ns: 50_000,
            calls: 1,
            max_ns: 50_000,
        },
    ];

    p.set_cross_adapter_transfer(Some(CrossAdapterTransferStats {
        source_adapter_id: "luid:00000000:00010203".to_owned(),
        dest_adapter_id: "luid:00000000:00040506".to_owned(),
        copy_latency_ns: 420_000,
        throughput_mb_s: 1425.5,
        dropped_offloads: 2,
        transport: "d3d12_copy".to_owned(),
    }));

    p.live_gpu_acquire();
    for step in 0..=LIVE_FRAME_BUFFER_SIZE {
        if let Some(enc) = host.encoders.borrow_mut().first_mut() {
            enc.ns = (step as u32 + 1) * 1_200_000;
            enc.calls = step as u32 + 1;
            enc.max_ns = 1_500_000;
        }
        p.frame_begin();
        host.enter_graphics();
        p.render_begin(&host);
        p.stage_begin(PassKind::GpuEncodeCopy, &host);
        p.stage_end(&host);
        p.render_end(&host);
        host.leave_graphics();
        p.frame_collect(&host);
    }

    let snap = p.live_gpu_tree();
    assert_eq!(snap.encode_lane.len(), 1);
    assert_eq!(snap.encode_lane[0].name, "NVENC H.264");
    assert_eq!(snap.encode_lane[0].lane, LaneKind::HardwareEncode);
    assert_eq!(snap.encode_lane[0].frame_ns, 1_200_000);

    let json = live_gpu_tree_json(&snap);
    assert!(json.contains("\"kind\":\"gpu_encode_copy\""));
    assert!(json.contains("\"lane\":\"graphics_render\""));
    assert!(json.contains("\"lane\":\"hardware_encode\""));
    assert!(json.contains("\"lane\":\"cross_adapter_transfer\""));
    assert!(json.contains("\"source_adapter_id\":\"luid:00000000:00010203\""));
    assert!(json.contains("\"dest_adapter_id\":\"luid:00000000:00040506\""));
    assert!(json.contains("\"throughput_mb_s\":1425.5"));
    assert!(json.contains("\"transport\":\"d3d12_copy\""));
}

#[test]
fn live_gpu_procs_seam_round_trips_consumers_and_json() {
    #[derive(Default)]
    struct ProcData {
        consumers: Option<i64>,
        json: Option<String>,
    }
    struct ProcHost {
        count: Cell<usize>,
        freed: Cell<bool>,
    }
    impl LiveHost for ProcHost {
        type Data = ProcData;
        type Json = CString;

        fn set_int(&self, data: &mut ProcData, name: &'static CStr, value: i64) {
            assert_eq!(name, CONSUMERS);
            data.consumers = Some(value);
        }
        fn set_string(&self, data: &mut ProcData, name: &'static CStr, value: &CStr) {
            assert_eq!(name, JSON);
            data.json = Some(value.to_string_lossy().into_owned());
        }
        fn live_gpu_acquire(&self) -> usize {
            let n = self.count.get() + 1;
            self.count.set(n);
            n
        }
        fn live_gpu_release(&self) -> usize {
            let n = self.count.get().saturating_sub(1);
            self.count.set(n);
            n
        }
        fn live_gpu_tree_json(&self) -> CString {
            CString::new("{\"active\":true}").expect("valid")
        }
        fn json<'a>(&self, json: &'a CString) -> &'a CStr {
            json.as_c_str()
        }
        fn free_json(&self, _: CString) {
            self.freed.set(true);
        }
    }

    let host = ProcHost {
        count: Cell::new(0),
        freed: Cell::new(false),
    };
    let mut data = ProcData::default();
    source_profiler_procs::live_gpu_acquire(&host, &mut data);
    assert_eq!(data.consumers, Some(1));
    source_profiler_procs::live_gpu_tree(&host, &mut data);
    assert_eq!(data.json.as_deref(), Some("{\"active\":true}"));
    assert!(host.freed.get());
    source_profiler_procs::live_gpu_release(&host, &mut data);
    assert_eq!(data.consumers, Some(0));
}

#[test]
fn live_gpu_profiler_automatically_wires_active_offload_and_encode_adapter_id() {
    use obs_gpu_offload::{
        CrossAdapterTransferSnapshot, clear_active_snapshot, publish_active_snapshot,
    };

    clear_active_snapshot();
    let p = SourceProfiler::new();
    p.live_gpu_acquire();
    let snap_idle = p.live_gpu_tree();
    assert!(snap_idle.cross_adapter_transfer.is_none());

    publish_active_snapshot(CrossAdapterTransferSnapshot {
        active: true,
        source_adapter_id: "0000:01:00.0".into(),
        dest_adapter_id: "0000:00:02.0".into(),
        copy_latency_ns: 950_000,
        throughput_mb_s: 1492.0,
        queue_depth: 1,
        ring_capacity: 3,
        dropped_offloads: 2,
        submitted_frames: 120,
        completed_frames: 118,
        transport: "D3D12-CrossAdapter".into(),
        pixel_format: "P010".into(),
        roles: Vec::new(),
    });

    let snap_live = p.live_gpu_tree();
    let xfer = snap_live
        .cross_adapter_transfer
        .as_ref()
        .expect("live cross-adapter transfer propagated");
    assert_eq!(xfer.source_adapter_id, "0000:01:00.0");
    assert_eq!(xfer.dest_adapter_id, "0000:00:02.0");
    assert_eq!(xfer.copy_latency_ns, 950_000);
    assert_eq!(xfer.dropped_offloads, 2);
    assert_eq!(xfer.transport, "D3D12-CrossAdapter");

    let json = live_gpu_tree_json(&snap_live);
    assert!(json.contains("\"transport\":\"D3D12-CrossAdapter\""));
    assert!(json.contains("\"dropped_offloads\":2"));

    clear_active_snapshot();
    p.live_gpu_release();
}

/// A host that allocates nothing itself, so a test counts only the profiler's
/// allocations. The names are borrowed, as libobs's are.
struct QuietHost {
    timers: Cell<Handle>,
    webcam: Cell<&'static str>,
    /// Whether the GPU timers have their values.
    ready: Cell<bool>,
}

impl QuietHost {
    fn label(&self, source: Handle) -> (&'static str, Option<&'static str>) {
        match source {
            SCENE_H => ("Main Scene", None),
            FILTER_OUTER_H => ("Blur", Some("obs-filters")),
            FILTER_INNER_H => ("Color Correction", Some("obs-filters")),
            WEBCAM_H => (self.webcam.get(), Some("v4l2")),
            _ => ("Preview Quad", None),
        }
    }
}

impl Host for QuietHost {
    fn now_ns(&self) -> u64 {
        0
    }
    fn enter_graphics(&self) {}
    fn leave_graphics(&self) {}
    fn timer_create(&self) -> Handle {
        self.timers.set(self.timers.get() + 1);
        self.timers.get()
    }
    fn timer_begin(&self, _: Handle) {}
    fn timer_end(&self, _: Handle) {}
    fn timer_get_data(&self, _: Handle) -> Option<u64> {
        self.ready.get().then_some(1_000)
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
        let (name, plugin) = self.label(source);
        SourceLabel {
            name: name.to_owned(),
            plugin: plugin.map(str::to_owned),
        }
    }
    fn with_source_label(&self, source: Handle, read: &mut dyn FnMut(&str, Option<&str>)) {
        let (name, plugin) = self.label(source);
        read(name, plugin);
    }
    fn source_kind(&self, source: Handle) -> LiveSourceKind {
        match source {
            SCENE_H => LiveSourceKind::Scene,
            FILTER_OUTER_H | FILTER_INNER_H => LiveSourceKind::Filter,
            _ => LiveSourceKind::Input,
        }
    }
}

/// Six scenes of a webcam behind two filters: 24 source passes and a stage.
fn quiet_passes(p: &SourceProfiler, host: &QuietHost) {
    p.frame_begin();
    p.render_begin(host);
    p.stage_begin(PassKind::CanvasComposite, host);
    let chain = [WEBCAM_H, FILTER_INNER_H, FILTER_OUTER_H, SCENE_H];
    for _ in 0..6 {
        for _ in chain {
            let _ = p.source_render_begin(host);
        }
        for source in chain {
            p.source_render_end(source, 0, 0, host);
        }
    }
    p.stage_end(host);
    p.render_end(host);
}

/// A live view that has shown a few frames.
fn quiet_live() -> (QuietHost, SourceProfiler) {
    let host = QuietHost {
        timers: Cell::new(0),
        webcam: Cell::new("Webcam"),
        ready: Cell::new(true),
    };
    let p = SourceProfiler::new();
    p.reset_video(60, 1, &host);
    p.live_gpu_acquire();
    for _ in 0..3 * LIVE_FRAME_BUFFER_SIZE {
        quiet_passes(&p, &host);
        p.frame_collect(&host);
    }
    assert_eq!(p.live_gpu_tree().passes[0].children.len(), 6);
    (host, p)
}

/// The passes run between the GPU timers that the live view shows (#7446).
#[test]
fn a_known_sources_passes_allocate_nothing() {
    let (host, p) = quiet_live();
    let mut allocs = 0;
    for _ in 0..60 {
        allocs += allocs_during(|| quiet_passes(&p, &host));
        p.frame_collect(&host);
    }
    assert_eq!(allocs, 0, "in 60 frames of 24 source passes");
}

/// A frame's tree needs its nodes' lists, but no name or path of its own.
#[test]
fn collecting_a_frame_copies_no_names() {
    let (host, p) = quiet_live();
    quiet_passes(&p, &host);
    let allocs = allocs_during(|| p.frame_collect(&host));
    assert!(allocs <= 25 * 4, "{allocs} allocations for 25 passes");
}

#[test]
fn a_renamed_source_shows_its_new_name() {
    let (host, p) = quiet_live();
    host.webcam.set("Desk Camera");
    for _ in 0..LIVE_FRAME_BUFFER_SIZE {
        quiet_passes(&p, &host);
        p.frame_collect(&host);
    }
    let tree = p.live_gpu_tree();
    let webcam = &tree.passes[0].children[0].children[0];
    assert_eq!(webcam.name, "Desk Camera");
    assert_eq!(webcam.plugin, "v4l2");
    assert_eq!(webcam.children[0].name, "Color Correction");
}

/// Sources come and go while no frame can be read back.
#[test]
fn skipped_frames_do_not_keep_the_labels_of_gone_sources() {
    let (host, p) = quiet_live();
    let known = p.live_gpu_labels();
    let shown = p.live_gpu_tree();
    host.ready.set(false);
    let frames = 10 * LIVE_EMA_WINDOW;
    let mut most = 0;
    for frame in 0..frames {
        p.frame_begin();
        p.render_begin(&host);
        for source in [WEBCAM_H, 0x1_0000 + usize::try_from(frame).unwrap()] {
            let _ = p.source_render_begin(&host);
            p.source_render_end(source, 0, 0, &host);
        }
        p.render_end(&host);
        p.frame_collect(&host);
        most = most.max(p.live_gpu_labels());
    }
    let skipped = p.live_gpu_tree();
    assert_eq!(skipped.frame_index, shown.frame_index, "no frame was read");
    assert!(skipped.skipped_frames > frames / 2);
    let limit = known + 2 * usize::try_from(LIVE_EMA_WINDOW).unwrap() + 2;
    assert!(most <= limit, "{most} labels, at most {limit} expected");

    // A source that was there all along still shows its current name.
    host.ready.set(true);
    host.webcam.set("Desk Camera");
    for _ in 0..2 * LIVE_FRAME_BUFFER_SIZE {
        quiet_passes(&p, &host);
        p.frame_collect(&host);
    }
    let tree = p.live_gpu_tree();
    assert!(tree.frame_index > shown.frame_index);
    let webcam = &tree.passes[0].children[0].children[0];
    assert_eq!(webcam.name, "Desk Camera");
}

fn node(
    name: &str,
    kind: PassKind,
    self_ns: u64,
    children: Vec<LiveGpuPassNode>,
) -> LiveGpuPassNode {
    let total_ns = self_ns + children.iter().map(|c| c.total_ns).sum::<u64>();
    LiveGpuPassNode {
        source: 0,
        name: name.into(),
        plugin: "core".into(),
        kind,
        lane: LaneKind::GraphicsRender,
        adapter_id: None,
        total_ns,
        self_ns,
        ema_total_ns: total_ns,
        ema_self_ns: self_ns,
        gpu_memory_bytes: 0,
        gpu_resources: 0,
        children,
    }
}

#[test]
fn a_filter_without_a_target_is_kept_without_a_copy() {
    let mask = node("Mask", PassKind::CanvasComposite, 5, Vec::new());
    let inner = node("Inner", PassKind::Filter, 10, vec![mask]);
    let tree = vec![node("Outer", PassKind::Filter, 20, vec![inner])];
    let expected = tree.clone();
    let mut got = Vec::new();
    // One list of the way down the chain.
    let allocs = allocs_during(|| got = normalize_filter_chains(tree));
    assert_eq!(got, expected);
    assert!(allocs <= 1, "{allocs} allocations");
}

#[test]
fn an_inverted_chain_keeps_the_side_passes_of_its_filters() {
    let side = node("Side", PassKind::ColorConvert, 5, Vec::new());
    let target = node("Cam", PassKind::Source, 100, Vec::new());
    let inner = node("Inner", PassKind::Filter, 10, vec![side.clone(), target]);
    let outer = node("Outer", PassKind::Filter, 20, vec![inner]);
    let mut cam = node(
        "Cam",
        PassKind::Source,
        100,
        vec![
            node("Inner", PassKind::Filter, 10, vec![side]),
            node("Outer", PassKind::Filter, 20, Vec::new()),
        ],
    );
    // Only the pass's own values are normalized; the averages come later.
    cam.ema_total_ns = 100;
    cam.children[0].ema_total_ns = 115;
    cam.children[1].ema_total_ns = 135;
    assert_eq!(normalize_filter_chains(vec![outer]), [cam]);
}
