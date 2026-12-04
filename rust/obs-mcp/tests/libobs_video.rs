//! obs-mcp over a libobs started like the application: video, audio, modules
//! and the record and stream outputs (#3317, #3312).
//!
//! Included by `obs-tests-app` under `bundled-native`, the only category that
//! links libobs. libobs is process-global, so each case re-execs this
//! executable with an exact selector and runs the body in the child (testing
//! policy, "Test binary budget").
//!
//! - `mcp_video_failures_degrade_to_errors` needs nothing but libobs: a graphics
//!   module that does not exist must leave the tools returning errors that say
//!   why, never crash.
//! - `mcp_screenshot_and_record_over_real_video` needs a graphics module, an X
//!   display (Tier 2 runs display tests under `xvfb-run`) and the plugins that
//!   provide `color_source_v3`, `ffmpeg_muxer`, `obs_x264` and `ffmpeg_aac`
//!   (`OBS_MCP_GRAPHICS_MODULE`, `OBS_MCP_DATA_PATH`, `OBS_MCP_MODULE_BIN`,
//!   `OBS_MCP_MODULE_DATA`, see `StartOptions::from_env`). Without them it
//!   prints a `SKIP` line and passes, unless `OBS_MCP_REQUIRE_VIDEO` is set,
//!   which turns every skip into a failure.
//! - `mcp_record_without_audio_mixer` needs the same, and injects the failure
//!   of libobs's audio mixer (`host::fail_audio_mixer`, test builds only):
//!   recording must still start, on the null audio path, and write a file
//!   with video (#3491).
//! - `mcp_profiler_run_over_real_video` needs the same graphics module and
//!   `color_source_v3`: a 1 s source profiler run through the tools ends,
//!   `wait_for profiler_run_ended` is satisfied and the results name the
//!   solid colour source (#5944).

use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

use obs_mcp::host::{Runtime, StartOptions};
use obs_mcp::tools::outputs::{OutputBackend, OutputKind};
use obs_mcp::tools::screenshot::CaptureBackend;
use obs_mcp::tools::sources::SourceBackend;
use serde_json::{Value, json};

const CHILD: &str = "OBS_MCP_LIBOBS_VIDEO_CHILD";

/// Runs `case` in a child process of this executable; the child runs `body`.
fn in_child(case: &str, body: fn()) {
    if std::env::var(CHILD).as_deref() == Ok(case) {
        body();
        return;
    }
    let selector = format!("{}::{case}", module_path!().split_once("::").unwrap().1);
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &selector, "--nocapture", "--test-threads=1"])
        .env(CHILD, case)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("1 passed"),
        "the child ran zero tests for {selector}"
    );
}

#[test]
fn mcp_video_failures_degrade_to_errors() {
    in_child("mcp_video_failures_degrade_to_errors", degraded);
}

#[test]
fn mcp_screenshot_and_record_over_real_video() {
    in_child("mcp_screenshot_and_record_over_real_video", real_video);
}

#[test]
fn mcp_profiler_run_over_real_video() {
    in_child("mcp_profiler_run_over_real_video", profiler_run);
}

fn profiler_run() {
    let options = StartOptions::from_env(Some(scratch("profiler")));
    let runtime = Runtime::start(&options).expect("libobs itself starts");
    if let Some(reason) = runtime.video_error() {
        return skip(&format!("no video: {reason}"));
    }
    let backend = Rc::new(runtime.backend());
    let created = SourceBackend::create(
        &*backend,
        "color_source_v3",
        "Solid",
        &json!({"color": COLOR_ABGR, "width": 64, "height": 32}),
    );
    if let Err(error) = created {
        return skip(&format!("no solid colour source: {error}"));
    }
    backend_scene(&backend);
    add_item("Main", "Solid");

    // Over MCP, as a client calls it: a 1 s run, a wait, the results.
    let mut server = obs_mcp::backend::ObsBackend::server(&backend);
    let started = tool(&mut server, "profiler_start", json!({"seconds": 1}));
    assert_eq!(started["isError"], false, "{started}");
    assert_eq!(started["structuredContent"]["active"], true, "{started}");
    let waited = tool(
        &mut server,
        "wait_for",
        json!({"condition": {"type": "profiler_run_ended"}, "timeout_ms": 15000}),
    );
    assert_eq!(waited["structuredContent"]["satisfied"], true, "{waited}");
    let status = tool(&mut server, "profiler_status", json!({}));
    assert_eq!(status["structuredContent"]["active"], false, "{status}");
    let results = tool(&mut server, "profiler_results", json!({}));
    let content = &results["structuredContent"];
    assert!(content["frames"].as_u64().unwrap_or(0) > 0, "{results}");
    let sources = content["sources"].as_array().expect("sources");
    assert!(
        sources.iter().any(|s| s["name"] == "Solid"),
        "the solid colour source is in the results: {results}"
    );
    assert!(
        !results.to_string().contains("gpu_render"),
        "a run without GPU timing has no GPU time: {results}"
    );

    // A run with GPU timing (#5957): the GPU fields come with the rows that
    // have GPU frames. A renderer without GPU timers (Metal) has none, so
    // the check is on the values where they are.
    let started = tool(
        &mut server,
        "profiler_start",
        json!({"gpu": true, "seconds": 1}),
    );
    assert_eq!(started["structuredContent"]["gpu"], true, "{started}");
    let waited = tool(
        &mut server,
        "wait_for",
        json!({"condition": {"type": "profiler_run_ended"}, "timeout_ms": 15000}),
    );
    assert_eq!(waited["structuredContent"]["satisfied"], true, "{waited}");
    let results = tool(&mut server, "profiler_results", json!({}));
    let content = &results["structuredContent"];
    let rows = content["plugins"]
        .as_array()
        .into_iter()
        .chain(content["sources"].as_array())
        .flatten();
    for row in rows {
        match (row.get("gpu_render_avg_ns"), row.get("gpu_render_max_ns")) {
            (Some(avg), Some(max)) => assert!(
                avg.as_u64() <= max.as_u64(),
                "the average is not over the maximum: {row}"
            ),
            (None, None) => {}
            _ => panic!("both GPU fields or none: {row}"),
        }
    }
    eprintln!("profiler GPU run results: {results}");
    drop(server);
}

#[test]
fn mcp_record_without_audio_mixer() {
    in_child("mcp_record_without_audio_mixer", record_without_audio_mixer);
}

fn record_without_audio_mixer() {
    let record_dir = scratch("no-audio");
    let options = StartOptions::from_env(Some(record_dir.clone()));
    obs_mcp::host::fail_audio_mixer();
    let runtime = Runtime::start(&options).expect("libobs itself starts");
    if let Some(reason) = runtime.video_error() {
        return skip(&format!("no video: {reason}"));
    }
    // SAFETY: libobs is started.
    assert!(
        unsafe { obs_sys::ffi::obs_get_audio() }.is_null(),
        "the injected failure left libobs without its audio mixer"
    );
    let backend = Rc::new(runtime.backend());
    let created = SourceBackend::create(
        &*backend,
        "color_source_v3",
        "Solid",
        &json!({"color": COLOR_ABGR, "width": 64, "height": 32}),
    );
    if let Err(error) = created {
        return skip(&format!("no solid colour source: {error}"));
    }
    backend_scene(&backend);
    add_item("Main", "Solid");
    if runtime_output_missing(&backend) {
        return skip("no record output (ffmpeg_muxer, obs_x264 or ffmpeg_aac missing)");
    }

    // Over MCP, as a client calls it.
    let mut server = obs_mcp::backend::ObsBackend::server(&backend);
    let result = tool(&mut server, "record_start", json!({}));
    assert_eq!(
        result["isError"], false,
        "record_start without audio: {result}"
    );
    wait_for("recorded bytes", || {
        let status = backend.status(OutputKind::Record);
        assert!(status.active, "the recording stopped by itself");
        status.bytes.unwrap_or(0) > 0
    });
    let result = tool(&mut server, "record_stop", json!({}));
    assert_eq!(result["isError"], false, "{result}");
    wait_for("the recording to stop", || {
        !backend.status(OutputKind::Record).active
    });
    let files: Vec<_> = std::fs::read_dir(&record_dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(files.len(), 1, "one recording file in {record_dir:?}");
    let bytes = std::fs::read(&files[0]).unwrap();
    // Matroska codec ids: an H.264 video track, and the silent AAC track.
    let has = |id: &[u8]| bytes.windows(id.len()).any(|w| w == id);
    assert!(has(b"V_MPEG4/ISO/AVC"), "no video track in {:?}", files[0]);
    assert!(has(b"A_AAC"), "no audio track in {:?}", files[0]);
    drop(server);
}

fn scratch(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("obs-mcp-{name}-{}", std::process::id()))
}

fn degraded() {
    let mut options = StartOptions::from_env(Some(scratch("degraded")));
    options.graphics_module = "libobs-module-that-does-not-exist".to_owned();
    let runtime = Runtime::start(&options).expect("libobs itself starts");
    let reason = runtime
        .video_error()
        .expect("video cannot start")
        .to_owned();
    assert!(
        reason.contains("libobs-module-that-does-not-exist"),
        "{reason}"
    );

    let backend = Rc::new(runtime.backend());
    let error = backend.capture(None, None, None).unwrap_err();
    assert!(error.contains("program"), "{error}");
    backend_scene(&backend);
    let error = backend.capture(Some("Main"), None, None).unwrap_err();
    assert!(error.contains(&reason), "{error}");

    let error = backend.start(OutputKind::Record).unwrap_err();
    assert!(error.contains("simple_file_output"), "{error}");
    assert!(error.contains("video"), "{error}");
    assert!(!backend.status(OutputKind::Record).active);
    assert!(backend.start(OutputKind::Stream).is_err());

    // The tools report the same errors to a client instead of failing the call.
    let mut server = obs_mcp::backend::ObsBackend::server(&backend);
    let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":"record_start","arguments":{}}});
    let mut out = Vec::new();
    server
        .serve(format!("{request}\n").as_bytes(), &mut out)
        .unwrap();
    let reply: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(reply["result"]["isError"], true, "{reply}");
}

fn backend_scene(backend: &obs_mcp::backend::ObsBackend) {
    use obs_mcp::tools::scenes::SceneBackend;
    SceneBackend::create(backend, "Main").unwrap();
    backend.set_current("Main").unwrap();
}

/// Reports why the real-video case cannot run: a skip, or a failure when
/// `OBS_MCP_REQUIRE_VIDEO` is set.
fn skip(why: &str) {
    assert!(
        std::env::var_os("OBS_MCP_REQUIRE_VIDEO").is_none(),
        "OBS_MCP_REQUIRE_VIDEO is set but: {why}"
    );
    println!("SKIP: {why}");
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// libobs stores a colour source's colour as `0xAABBGGRR`.
const COLOR_ABGR: u32 = 0xFF_E0_80_20;
const COLOR_RGBA: [u8; 4] = [0x20, 0x80, 0xE0, 0xFF];
const TOLERANCE: u8 = 4;

fn assert_solid(rgba: &[u8], what: &str) {
    for (i, pixel) in rgba.as_chunks::<4>().0.iter().enumerate() {
        for (channel, (got, want)) in pixel.iter().zip(COLOR_RGBA).enumerate() {
            assert!(
                got.abs_diff(want) <= TOLERANCE,
                "{what}: pixel {i} channel {channel} is {got}, expected {want} (pixel {pixel:?})"
            );
        }
    }
}

fn real_video() {
    let record_dir = scratch("record");
    let options = StartOptions::from_env(Some(record_dir.clone()));
    let runtime = Runtime::start(&options).expect("libobs itself starts");
    if let Some(reason) = runtime.video_error() {
        return skip(&format!("no video: {reason}"));
    }
    let backend = Rc::new(runtime.backend());

    let created = SourceBackend::create(
        &*backend,
        "color_source_v3",
        "Solid",
        &json!({"color": COLOR_ABGR, "width": 64, "height": 32}),
    );
    if let Err(error) = created {
        return skip(&format!("no solid colour source: {error}"));
    }
    backend_scene(&backend);
    add_item("Main", "Solid");

    // The source at its native size, then scaled keeping the aspect ratio,
    // then to an explicit size.
    let native = backend.capture(Some("Solid"), None, None).unwrap();
    assert_eq!((native.width, native.height), (64, 32));
    assert_eq!(native.rgba.len(), 64 * 32 * 4);
    assert_solid(&native.rgba, "native");
    let half = backend.capture(Some("Solid"), Some(32), None).unwrap();
    assert_eq!((half.width, half.height), (32, 16));
    assert_solid(&half.rgba, "half width, aspect kept");
    let tall = backend.capture(Some("Solid"), None, Some(64)).unwrap();
    assert_eq!((tall.width, tall.height), (128, 64));
    assert_solid(&tall.rgba, "double height, aspect kept");
    let boxed = backend.capture(Some("Solid"), Some(10), Some(20)).unwrap();
    assert_eq!((boxed.width, boxed.height), (10, 20));
    assert_solid(&boxed.rgba, "explicit size");

    // The program scene is the canvas: the source sits in its top left corner
    // and the rest is transparent.
    let scene = backend.capture(None, None, None).unwrap();
    assert_eq!((scene.width, scene.height), options.size);
    let at = |x: usize, y: usize| {
        let i = (y * scene.width as usize + x) * 4;
        &scene.rgba[i..i + 4]
    };
    assert_solid(at(10, 10), "scene, inside the source");
    assert_eq!(
        at(scene.width as usize - 1, scene.height as usize - 1)[3],
        0
    );

    // Over MCP the same image arrives as a PNG of the right size.
    let mut server = obs_mcp::backend::ObsBackend::server(&backend);
    let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":"screenshot","arguments":{"source":"Solid","width":32}}});
    let mut out = Vec::new();
    server
        .serve(format!("{request}\n").as_bytes(), &mut out)
        .unwrap();
    let reply: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    let image = &reply["result"]["content"][0];
    assert_eq!(image["mimeType"], "image/png", "{reply}");
    let png = decode_base64(image["data"].as_str().unwrap());
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 32);
    assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 16);

    red_scene_over_mcp_tools(&mut server, &backend, options.size);

    // record_start -> record_status(active, bytes > 0) -> record_stop.
    if runtime_output_missing(&backend) {
        return skip("no record output (ffmpeg_muxer, obs_x264 or ffmpeg_aac missing)");
    }
    assert!(!backend.status(OutputKind::Record).active);
    backend.start(OutputKind::Record).unwrap();
    assert!(
        backend.start(OutputKind::Record).is_err(),
        "already running"
    );
    wait_for("recorded bytes", || {
        let status = backend.status(OutputKind::Record);
        assert!(status.active, "the recording stopped by itself");
        status.bytes.unwrap_or(0) > 0
    });
    backend.stop(OutputKind::Record).unwrap();
    wait_for("the recording to stop", || {
        !backend.status(OutputKind::Record).active
    });
    let files: Vec<_> = std::fs::read_dir(&record_dir)
        .unwrap()
        .map(|e| e.unwrap().metadata().unwrap().len())
        .collect();
    assert_eq!(files.len(), 1, "one recording file in {record_dir:?}");
    assert!(files[0] > 0);
    drop(server);
}

/// Calls `name` and returns the tool result.
fn tool(server: &mut obs_mcp::server::Server, name: &str, arguments: Value) -> Value {
    let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
        "params":{"name":name,"arguments":arguments}});
    let mut out = Vec::new();
    server
        .serve(format!("{request}\n").as_bytes(), &mut out)
        .unwrap();
    let reply: Value = serde_json::from_slice(&out).unwrap();
    reply["result"].clone()
}

/// The workflow of a real client (#3338, #3339): make a scene, put a red
/// source in it with the tools alone, and see red in the program screenshot.
fn red_scene_over_mcp_tools(
    server: &mut obs_mcp::server::Server,
    backend: &obs_mcp::backend::ObsBackend,
    size: (u32, u32),
) {
    use obs_mcp::tools::scenes::SceneBackend as _;
    let result = tool(server, "scene_create", json!({"name": "Red Scene"}));
    assert_eq!(result["isError"], false, "{result}");
    // Main is already the program scene, so the new one is not made current.
    assert_eq!(backend.current().as_deref(), Some("Main"));
    let result = tool(server, "scene_set_current", json!({"name": "Red Scene"}));
    assert_eq!(result["isError"], false, "{result}");

    let result = tool(
        server,
        "source_create",
        json!({"kind": "color_source_v3", "name": "red",
            "settings": {"color": 0xFF00_00FF_u32, "width": 320, "height": 240},
            "scene": "Red Scene", "position": {"x": 100, "y": 50}}),
    );
    assert_eq!(result["isError"], false, "{result}");
    let created: Value =
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(created["scene"], "Red Scene", "{created}");

    // The listed item id drives the other item tools.
    let result = tool(server, "scene_items_list", json!({"scene": "Red Scene"}));
    assert_eq!(result["isError"], false, "{result}");
    let listed: Value =
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    let items = listed["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{listed}");
    assert_eq!(items[0]["source"], "red");
    assert_eq!(items[0]["visible"], true);
    assert_eq!(items[0]["position"], json!({"x": 100.0, "y": 50.0}));
    assert_eq!(items[0]["item"], created["item"]);

    let screenshot = tool(server, "screenshot", json!({}));
    assert_eq!(screenshot["isError"], false, "{screenshot}");
    let info: Value =
        serde_json::from_str(screenshot["content"][1]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        info,
        json!({"width": size.0, "height": size.1, "source": null})
    );

    let frame = backend.capture(None, None, None).unwrap();
    let at = |x: usize, y: usize| {
        let i = (y * frame.width as usize + x) * 4;
        frame.rgba[i..i + 4].to_vec()
    };
    for (x, y) in [(105, 55), (300, 200), (415, 285)] {
        let pixel = at(x, y);
        assert!(
            pixel[0] >= 0xFB && pixel[1] <= 4 && pixel[2] <= 4 && pixel[3] >= 0xFB,
            "red expected at ({x}, {y}), got {pixel:?}"
        );
    }
    for (x, y) in [(10, 10), (95, 45), (425, 295), (1270, 710)] {
        assert_eq!(at(x, y)[3], 0, "nothing expected at ({x}, {y})");
    }

    // Hidden through its listed id, the item leaves the program output.
    let id = created["item"].clone();
    let result = tool(
        server,
        "scene_item_set_visible",
        json!({"scene": "Red Scene", "item": id, "visible": false}),
    );
    assert_eq!(result["isError"], false, "{result}");
    let frame = backend.capture(None, None, None).unwrap();
    let i = (200 * frame.width as usize + 300) * 4;
    assert_eq!(frame.rgba[i + 3], 0, "a hidden item draws nothing");
}

/// Whether starting the record output fails because it was never created.
fn runtime_output_missing(backend: &obs_mcp::backend::ObsBackend) -> bool {
    backend
        .stop(OutputKind::Record)
        .err()
        .is_some_and(|e| e.contains("no output named"))
}

/// Puts `source` in `scene` (there is no add-item tool yet).
fn add_item(scene: &str, source: &str) {
    use obs_sys::ffi::*;
    let scene = std::ffi::CString::new(scene).unwrap();
    let source = std::ffi::CString::new(source).unwrap();
    // SAFETY: libobs is started; names are NUL-terminated; references taken
    // here are released before returning.
    unsafe {
        let scene_source = obs_get_source_by_name(scene.as_ptr());
        let child = obs_get_source_by_name(source.as_ptr());
        assert!(!scene_source.is_null() && !child.is_null());
        assert!(!obs_scene_add(obs_scene_from_source(scene_source), child).is_null());
        obs_source_release(child);
        obs_source_release(scene_source);
    }
}

fn decode_base64(text: &str) -> Vec<u8> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .unwrap()
}
