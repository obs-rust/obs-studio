//! Source profiler run tools (#5944) over a fake backend; no additional
//! test executable.
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use obs_mcp::server::{Server, ToolError, ToolRegistry};
use obs_mcp::tools::EmptyInput;
use obs_mcp::tools::profiler::{
    ProfilerBackend, ProfilerPlugin, ProfilerResults, ProfilerSource, ProfilerStartInput,
    ProfilerStatus, parse_results, parse_status, register, run_ended,
};
use obs_mcp::tools::waiting::LastValue;
use serde_json::{Value, json};

/// The JSON the procs of #5939 return (`docs/source-profiler.md`).
const STATUS: &str = r#"{"active":true,"gpu":false,"frames":120,"seconds_left":6}"#;
const RESULTS: &str = concat!(
    r#"{"active":false,"frames":2,"plugins":[{"plugin":"distroav","render_avg_ns":3000000,"#,
    r#""render_max_ns":4000000,"tick_avg_ns":100000,"late_frames":1}],"sources":[{"name":"Cam \"2\"","#,
    r#""plugin":"distroav","render_avg_ns":3000000,"render_max_ns":4000000,"tick_avg_ns":100000,"#,
    r#""late_frames":1,"removed":true}]}"#
);

/// A run with GPU time (#5957): the fields are on the rows that have GPU
/// frames only.
const RESULTS_GPU: &str = concat!(
    r#"{"active":false,"frames":2,"plugins":[{"plugin":"distroav","render_avg_ns":3000000,"#,
    r#""render_max_ns":4000000,"gpu_render_avg_ns":1500000,"gpu_render_max_ns":2000000,"#,
    r#""tick_avg_ns":100000,"late_frames":1},{"plugin":"core","render_avg_ns":5,"render_max_ns":5,"#,
    r#""tick_avg_ns":5,"late_frames":0}],"sources":[{"name":"Cam","plugin":"distroav","#,
    r#""render_avg_ns":3000000,"render_max_ns":4000000,"gpu_render_avg_ns":1500000,"#,
    r#""gpu_render_max_ns":2000000,"tick_avg_ns":100000,"late_frames":1,"removed":false}]}"#
);

#[derive(Default)]
struct Fake {
    /// The results JSON; [`RESULTS`] when unset.
    results: Option<&'static str>,
    no_frame_rate: bool,
    started: RefCell<Vec<(bool, u32)>>,
    active: Cell<bool>,
}

impl ProfilerBackend for Fake {
    fn profiler_start(&self, request: ProfilerStartInput) -> Result<ProfilerStatus, ToolError> {
        if self.no_frame_rate && request.seconds != 0 {
            return Err(ToolError::not_ready("no frame rate"));
        }
        self.started
            .borrow_mut()
            .push((request.gpu, request.seconds));
        self.active.set(true);
        self.profiler_status(EmptyInput {})
    }
    fn profiler_stop(&self, request: EmptyInput) -> Result<ProfilerStatus, ToolError> {
        self.active.set(false);
        self.profiler_status(request)
    }
    fn profiler_status(&self, _: EmptyInput) -> Result<ProfilerStatus, ToolError> {
        Ok(ProfilerStatus {
            active: self.active.get(),
            ..ProfilerStatus::default()
        })
    }
    fn profiler_results(&self, _: EmptyInput) -> Result<ProfilerResults, ToolError> {
        parse_results(self.results.unwrap_or(RESULTS))
    }
}

fn rpc(server: &mut Server, name: &str, arguments: Value) -> Value {
    let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":arguments}}).to_string()+"\n";
    let mut output = Vec::new();
    server.serve(request.as_bytes(), &mut output).unwrap();
    serde_json::from_slice(&output).unwrap()
}

fn server(fake: Fake) -> (Server, Rc<Fake>) {
    let fake = Rc::new(fake);
    let backend: Rc<dyn ProfilerBackend> = Rc::clone(&fake) as _;
    let mut tools = ToolRegistry::new();
    register(&mut tools, &backend);
    assert_eq!(tools.list()["tools"].as_array().unwrap().len(), 4);
    (Server::with_tools(tools), fake)
}

#[test]
fn the_procs_json_parses_into_typed_values() {
    assert_eq!(
        parse_status(STATUS).unwrap(),
        ProfilerStatus {
            active: true,
            gpu: false,
            frames: 120,
            seconds_left: Some(6),
        }
    );
    assert_eq!(
        parse_status(r#"{"active":false,"gpu":false,"frames":0,"seconds_left":null}"#)
            .unwrap()
            .seconds_left,
        None
    );
    assert_eq!(
        parse_results(RESULTS).unwrap(),
        ProfilerResults {
            active: false,
            frames: 2,
            plugins: vec![ProfilerPlugin {
                plugin: "distroav".into(),
                render_avg_ns: 3_000_000,
                render_max_ns: 4_000_000,
                gpu_render_avg_ns: None,
                gpu_render_max_ns: None,
                tick_avg_ns: 100_000,
                late_frames: 1,
                ..ProfilerPlugin::default()
            }],
            sources: vec![ProfilerSource {
                name: "Cam \"2\"".into(),
                plugin: "distroav".into(),
                render_avg_ns: 3_000_000,
                render_max_ns: 4_000_000,
                gpu_render_avg_ns: None,
                gpu_render_max_ns: None,
                tick_avg_ns: 100_000,
                late_frames: 1,
                removed: true,
                ..ProfilerSource::default()
            }],
            encoders: Vec::new(),
            outputs: Vec::new(),
            settings: Vec::new(),
            gpu_memory: Vec::new(),
        }
    );
    // A proc that changed its fields is a processing failure (702).
    assert_eq!(parse_status(r#"{"running":true}"#).unwrap_err().code, 702);
}

#[test]
fn the_tools_start_stop_and_read_a_run() {
    let (mut server, fake) = server(Fake::default());
    let started = rpc(&mut server, "profiler_start", json!({}));
    assert_eq!(started["result"]["isError"], false);
    assert_eq!(started["result"]["structuredContent"]["active"], true);
    rpc(
        &mut server,
        "profiler_start",
        json!({"gpu": true, "seconds": 600}),
    );
    assert_eq!(
        *fake.started.borrow(),
        [(false, 0), (true, 600)],
        "defaults, then both"
    );
    let stopped = rpc(&mut server, "profiler_stop", json!({}));
    assert_eq!(stopped["result"]["structuredContent"]["active"], false);
    let results = rpc(&mut server, "profiler_results", json!({}));
    let content = &results["result"]["structuredContent"];
    assert_eq!(content["frames"], 2);
    assert_eq!(content["plugins"][0]["plugin"], "distroav");
    assert_eq!(content["sources"][0]["removed"], true);
    assert_eq!(
        rpc(&mut server, "profiler_start", json!({"typo": 1}))["error"]["code"],
        -32602,
        "unknown fields are rejected"
    );
}

#[test]
fn a_duration_without_a_frame_rate_is_not_ready() {
    let (mut server, _) = server(Fake {
        no_frame_rate: true,
        ..Fake::default()
    });
    let response = rpc(&mut server, "profiler_start", json!({"seconds": 10}));
    assert_eq!(response["result"]["isError"], true);
    assert_eq!(response["result"]["structuredContent"]["code"], 207);
}

#[test]
fn wait_for_a_run_end_is_satisfied_when_no_run_is_active() {
    let running = run_ended(&ProfilerStatus {
        active: true,
        frames: 40,
        ..ProfilerStatus::default()
    });
    assert!(!running.satisfied);
    assert!(matches!(
        running.value,
        LastValue::Profiler {
            active: true,
            frames: 40
        }
    ));
    let ended = run_ended(&ProfilerStatus {
        frames: 300,
        ..ProfilerStatus::default()
    });
    assert!(ended.satisfied);
}

#[test]
fn gpu_time_reaches_the_client_only_where_measured() {
    let (mut with_gpu, _) = server(Fake {
        results: Some(RESULTS_GPU),
        ..Fake::default()
    });
    let results = rpc(&mut with_gpu, "profiler_results", json!({}));
    let content = &results["result"]["structuredContent"];
    let distroav = &content["plugins"][0];
    assert_eq!(distroav["gpu_render_avg_ns"], 1_500_000, "{results}");
    assert_eq!(distroav["gpu_render_max_ns"], 2_000_000, "{results}");
    let core = content["plugins"][1].as_object().expect("core");
    assert!(!core.contains_key("gpu_render_avg_ns"), "{results}");
    assert_eq!(
        content["sources"][0]["gpu_render_avg_ns"], 1_500_000,
        "{results}"
    );
    assert_eq!(
        content["sources"][0]["gpu_render_max_ns"], 2_000_000,
        "{results}"
    );

    // Without GPU time the rows have no GPU fields.
    let (mut without, _) = server(Fake::default());
    let results = rpc(&mut without, "profiler_results", json!({}));
    let text = results["result"]["structuredContent"].to_string();
    assert!(!text.contains("gpu_render"), "{text}");
}

/// A run with an async video source (#5992): the frame queue fields are on
/// its rows only.
const RESULTS_QUEUE: &str = concat!(
    r#"{"active":false,"frames":3,"plugins":[{"plugin":"distroav","render_avg_ns":1,"render_max_ns":1,"#,
    r#""tick_avg_ns":1,"late_frames":0,"queue_max":4,"dropped_frames":3,"refused_frames":1},"#,
    r#"{"plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0}],"#,
    r#""sources":[{"name":"Cam","plugin":"distroav","render_avg_ns":1,"render_max_ns":1,"#,
    r#""tick_avg_ns":1,"late_frames":0,"queue_avg_milli":2333,"queue_max":4,"dropped_frames":3,"#,
    r#""refused_frames":1,"input_fps_milli":60000,"rendered_fps_milli":20000,"removed":false}]}"#
);

#[test]
fn the_frame_queue_reaches_the_client_only_for_async_sources() {
    let (mut with_queue, _) = server(Fake {
        results: Some(RESULTS_QUEUE),
        ..Fake::default()
    });
    let results = rpc(&mut with_queue, "profiler_results", json!({}));
    let content = &results["result"]["structuredContent"];
    let plugin = &content["plugins"][0];
    assert_eq!(plugin["queue_max"], 4, "{results}");
    assert_eq!(plugin["dropped_frames"], 3, "{results}");
    assert_eq!(plugin["refused_frames"], 1, "{results}");
    let core = content["plugins"][1].as_object().expect("core");
    assert!(!core.contains_key("queue_max"), "{results}");
    let source = &content["sources"][0];
    for (key, value) in [
        ("queue_avg_milli", 2333),
        ("queue_max", 4),
        ("dropped_frames", 3),
        ("refused_frames", 1),
        ("input_fps_milli", 60000),
        ("rendered_fps_milli", 20000),
    ] {
        assert_eq!(source[key], value, "{key}: {results}");
    }

    let (mut without, _) = server(Fake::default());
    let results = rpc(&mut without, "profiler_results", json!({}));
    let text = results["result"]["structuredContent"].to_string();
    assert!(!text.contains("queue"), "{text}");
}

/// A run with sources with audio (#5996): the audio queue fields are on
/// their rows only.
const RESULTS_AUDIO: &str = concat!(
    r#"{"active":false,"frames":3,"plugins":[{"plugin":"linux-alsa","render_avg_ns":0,"render_max_ns":0,"#,
    r#""tick_avg_ns":1,"late_frames":0,"audio_queued_max_ns":20000000,"audio_buffering_added_ns":30000000,"#,
    r#""audio_dropped_ns":12000000,"audio_restarts":1},{"plugin":"core","render_avg_ns":1,"render_max_ns":1,"#,
    r#""tick_avg_ns":1,"late_frames":0}],"sources":[{"name":"Mic","plugin":"linux-alsa","render_avg_ns":0,"#,
    r#""render_max_ns":0,"tick_avg_ns":1,"late_frames":0,"audio_queued_avg_ns":11666666,"#,
    r#""audio_queued_max_ns":20000000,"audio_buffering_added_ns":30000000,"audio_dropped_ns":12000000,"#,
    r#""audio_restarts":1,"removed":false}]}"#
);

#[test]
fn the_audio_queue_reaches_the_client_only_for_sources_with_audio() {
    let (mut with_audio, _) = server(Fake {
        results: Some(RESULTS_AUDIO),
        ..Fake::default()
    });
    let results = rpc(&mut with_audio, "profiler_results", json!({}));
    let content = &results["result"]["structuredContent"];
    let plugin = &content["plugins"][0];
    for (key, value) in [
        ("audio_queued_max_ns", 20_000_000),
        ("audio_buffering_added_ns", 30_000_000),
        ("audio_dropped_ns", 12_000_000),
        ("audio_restarts", 1),
    ] {
        assert_eq!(plugin[key], value, "{key}: {results}");
    }
    let core = content["plugins"][1].as_object().expect("core");
    assert!(!core.contains_key("audio_restarts"), "{results}");
    assert_eq!(
        content["sources"][0]["audio_queued_avg_ns"], 11_666_666,
        "{results}"
    );
    assert_eq!(content["sources"][0]["audio_restarts"], 1, "{results}");

    let (mut without, _) = server(Fake::default());
    let results = rpc(&mut without, "profiler_results", json!({}));
    let text = results["result"]["structuredContent"].to_string();
    assert!(!text.contains("audio_"), "{text}");
}

/// A run with an audio filter (#6015): the audio filter fields are on the
/// filter's and its plugin's rows only.
const RESULTS_AUDIO_FILTER: &str = concat!(
    r#"{"active":false,"frames":3,"plugins":[{"plugin":"obs-filters","render_avg_ns":0,"render_max_ns":0,"#,
    r#""tick_avg_ns":1,"late_frames":0,"audio_filter_ns":1333333,"audio_filter_max_ns":400000,"#,
    r#""audio_filter_calls":30},{"plugin":"core","render_avg_ns":1,"render_max_ns":1,"#,
    r#""tick_avg_ns":1,"late_frames":0}],"sources":[{"name":"Noise Suppression","plugin":"obs-filters","#,
    r#""render_avg_ns":0,"render_max_ns":0,"tick_avg_ns":1,"late_frames":0,"audio_filter_ns":833333,"#,
    r#""audio_filter_max_ns":300000,"audio_filter_calls":20,"removed":false}]}"#
);

/// A run with a video and an audio encoder (#6046): obs-x264 has encoders
/// only, so its row has no source time.
const RESULTS_ENCODERS: &str = concat!(
    r#"{"active":false,"frames":3,"plugins":[{"plugin":"core","render_avg_ns":1,"render_max_ns":1,"#,
    r#""tick_avg_ns":1,"late_frames":0},{"plugin":"obs-x264","render_avg_ns":0,"render_max_ns":0,"#,
    r#""tick_avg_ns":0,"late_frames":0,"encode_ns":833333,"encode_max_ns":300000,"encode_calls":20}],"#,
    r#""sources":[{"name":"Scene","plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"#,
    r#""late_frames":0,"removed":false}],"encoders":[{"name":"Video","plugin":"obs-x264","type":"video","#,
    r#""encode_ns":833333,"encode_max_ns":300000,"encode_calls":20,"removed":false},"#,
    r#"{"name":"Audio","plugin":"obs-ffmpeg","type":"audio","encode_ns":500000,"encode_max_ns":400000,"#,
    r#""encode_calls":10,"removed":true}]}"#
);

/// A run with a raw and an encoded output (#6057): obs-avip has outputs
/// only, so its row has no source time.
const RESULTS_OUTPUTS: &str = concat!(
    r#"{"active":false,"frames":3,"plugins":[{"plugin":"core","render_avg_ns":1,"render_max_ns":1,"#,
    r#""tick_avg_ns":1,"late_frames":0},{"plugin":"obs-avip","render_avg_ns":0,"render_max_ns":0,"#,
    r#""tick_avg_ns":0,"late_frames":0,"output_ns":833333,"output_max_ns":300000,"output_calls":20}],"#,
    r#""sources":[{"name":"Scene","plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"#,
    r#""late_frames":0,"removed":false}],"outputs":[{"name":"NDI","plugin":"obs-avip","type":"raw","#,
    r#""output_ns":833333,"output_max_ns":300000,"output_calls":20,"removed":false},"#,
    r#"{"name":"Recording","plugin":"obs-ffmpeg","type":"encoded","output_ns":500000,"#,
    r#""output_max_ns":400000,"output_calls":10,"removed":true}]}"#
);

/// A run with settings calls (#6085): obs-x264 has an encoder update only,
/// so its row has no source time and no properties fields.
const RESULTS_SETTINGS: &str = concat!(
    r#"{"active":false,"frames":3,"plugins":[{"plugin":"core","render_avg_ns":1,"render_max_ns":1,"#,
    r#""tick_avg_ns":1,"late_frames":0,"update_ns":5000000,"update_max_ns":3000000,"update_calls":2,"#,
    r#""properties_ns":30000000,"properties_max_ns":30000000,"properties_calls":1},"#,
    r#"{"plugin":"obs-x264","render_avg_ns":0,"render_max_ns":0,"tick_avg_ns":0,"late_frames":0,"#,
    r#""update_ns":1000000,"update_max_ns":1000000,"update_calls":1}],"#,
    r#""sources":[{"name":"Scene","plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"#,
    r#""late_frames":0,"removed":false}],"settings":[{"name":"Browser","plugin":"core","type":"source","#,
    r#""update_ns":5000000,"update_max_ns":3000000,"update_calls":2,"properties_ns":30000000,"#,
    r#""properties_max_ns":30000000,"properties_calls":1},{"name":"Stream","plugin":"obs-x264","#,
    r#""type":"encoder","update_ns":1000000,"update_max_ns":1000000,"update_calls":1,"#,
    r#""properties_ns":0,"properties_max_ns":0,"properties_calls":0}]}"#
);

/// A run with GPU memory (#6087): a source of obs-image-source that was
/// removed with a texture alive, and a core filter.
const RESULTS_GPU_MEMORY: &str = concat!(
    r#"{"active":false,"frames":3,"plugins":[{"plugin":"core","render_avg_ns":1,"render_max_ns":1,"#,
    r#""tick_avg_ns":1,"late_frames":0,"gpu_mem_bytes":16384,"gpu_mem_peak_bytes":32768,"#,
    r#""gpu_mem_resources":1,"gpu_mem_creates":4,"gpu_mem_destroys":4},"#,
    r#"{"plugin":"image-source","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"late_frames":0,"#,
    r#""gpu_mem_bytes":8294400,"gpu_mem_peak_bytes":8294400,"gpu_mem_resources":1,"#,
    r#""gpu_mem_creates":1,"gpu_mem_destroys":0}],"#,
    r#""sources":[{"name":"Scene","plugin":"core","render_avg_ns":1,"render_max_ns":1,"tick_avg_ns":1,"#,
    r#""late_frames":0,"removed":false}],"gpu_memory":[{"name":"Logo","plugin":"image-source","#,
    r#""bytes":8294400,"peak_bytes":8294400,"resources":1,"creates":1,"destroys":0,"removed":true},"#,
    r#"{"name":"Blur","plugin":"core","bytes":16384,"peak_bytes":32768,"resources":1,"creates":4,"#,
    r#""destroys":4,"removed":false}]}"#
);

#[test]
fn the_gpu_memory_reaches_the_client() {
    let (mut with_gpu, _) = server(Fake {
        results: Some(RESULTS_GPU_MEMORY),
        ..Fake::default()
    });
    let results = rpc(&mut with_gpu, "profiler_results", json!({}));
    let content = &results["result"]["structuredContent"];
    let core = &content["plugins"][0];
    for (key, value) in [
        ("gpu_mem_bytes", 16_384),
        ("gpu_mem_peak_bytes", 32_768),
        ("gpu_mem_resources", 1),
        ("gpu_mem_creates", 4),
        ("gpu_mem_destroys", 4),
    ] {
        assert_eq!(core[key], value, "{key}: {results}");
    }
    assert_eq!(
        content["gpu_memory"],
        json!([
            {"name": "Logo", "plugin": "image-source", "bytes": 8_294_400,
             "peak_bytes": 8_294_400, "resources": 1, "creates": 1, "destroys": 0,
             "removed": true},
            {"name": "Blur", "plugin": "core", "bytes": 16_384, "peak_bytes": 32_768,
             "resources": 1, "creates": 4, "destroys": 4, "removed": false}
        ]),
        "{results}"
    );

    let (mut without, _) = server(Fake::default());
    let results = rpc(&mut without, "profiler_results", json!({}));
    let text = results["result"]["structuredContent"].to_string();
    assert!(!text.contains("gpu_mem"), "{text}");
    assert!(!text.contains("\"gpu_memory\""), "{text}");
}

#[test]
fn the_settings_time_reaches_the_client() {
    let (mut with_settings, _) = server(Fake {
        results: Some(RESULTS_SETTINGS),
        ..Fake::default()
    });
    let results = rpc(&mut with_settings, "profiler_results", json!({}));
    let content = &results["result"]["structuredContent"];
    let core = &content["plugins"][0];
    for (key, value) in [
        ("update_ns", 5_000_000),
        ("update_max_ns", 3_000_000),
        ("update_calls", 2),
        ("properties_ns", 30_000_000),
        ("properties_max_ns", 30_000_000),
        ("properties_calls", 1),
    ] {
        assert_eq!(core[key], value, "{key}: {results}");
    }
    let x264 = content["plugins"][1].as_object().expect("obs-x264");
    assert_eq!(x264["update_calls"], 1, "{results}");
    assert!(!x264.contains_key("properties_ns"), "{results}");
    assert_eq!(
        content["settings"],
        json!([
            {"name": "Browser", "plugin": "core", "type": "source", "update_ns": 5_000_000,
             "update_max_ns": 3_000_000, "update_calls": 2, "properties_ns": 30_000_000,
             "properties_max_ns": 30_000_000, "properties_calls": 1},
            {"name": "Stream", "plugin": "obs-x264", "type": "encoder", "update_ns": 1_000_000,
             "update_max_ns": 1_000_000, "update_calls": 1, "properties_ns": 0,
             "properties_max_ns": 0, "properties_calls": 0}
        ]),
        "{results}"
    );

    let (mut without, _) = server(Fake::default());
    let results = rpc(&mut without, "profiler_results", json!({}));
    let text = results["result"]["structuredContent"].to_string();
    assert!(!text.contains("update_"), "{text}");
    assert!(!text.contains("\"settings\""), "{text}");
}

#[test]
fn the_output_time_reaches_the_client() {
    let (mut with_outputs, _) = server(Fake {
        results: Some(RESULTS_OUTPUTS),
        ..Fake::default()
    });
    let results = rpc(&mut with_outputs, "profiler_results", json!({}));
    let content = &results["result"]["structuredContent"];
    let avip = &content["plugins"][1];
    for (key, value) in [
        ("output_ns", 833_333),
        ("output_max_ns", 300_000),
        ("output_calls", 20),
    ] {
        assert_eq!(avip[key], value, "{key}: {results}");
    }
    let core = content["plugins"][0].as_object().expect("core");
    assert!(!core.contains_key("output_ns"), "{results}");
    assert_eq!(
        content["outputs"],
        json!([
            {"name": "NDI", "plugin": "obs-avip", "type": "raw", "output_ns": 833_333,
             "output_max_ns": 300_000, "output_calls": 20, "removed": false},
            {"name": "Recording", "plugin": "obs-ffmpeg", "type": "encoded", "output_ns": 500_000,
             "output_max_ns": 400_000, "output_calls": 10, "removed": true}
        ]),
        "{results}"
    );

    let (mut without, _) = server(Fake::default());
    let results = rpc(&mut without, "profiler_results", json!({}));
    let text = results["result"]["structuredContent"].to_string();
    assert!(!text.contains("output_"), "{text}");
    assert!(!text.contains("\"outputs\""), "{text}");
}

#[test]
fn the_encoder_time_reaches_the_client() {
    let (mut with_encoders, _) = server(Fake {
        results: Some(RESULTS_ENCODERS),
        ..Fake::default()
    });
    let results = rpc(&mut with_encoders, "profiler_results", json!({}));
    let content = &results["result"]["structuredContent"];
    let x264 = &content["plugins"][1];
    for (key, value) in [
        ("encode_ns", 833_333),
        ("encode_max_ns", 300_000),
        ("encode_calls", 20),
    ] {
        assert_eq!(x264[key], value, "{key}: {results}");
    }
    let core = content["plugins"][0].as_object().expect("core");
    assert!(!core.contains_key("encode_ns"), "{results}");
    assert_eq!(
        content["encoders"],
        json!([
            {"name": "Video", "plugin": "obs-x264", "type": "video", "encode_ns": 833_333,
             "encode_max_ns": 300_000, "encode_calls": 20, "removed": false},
            {"name": "Audio", "plugin": "obs-ffmpeg", "type": "audio", "encode_ns": 500_000,
             "encode_max_ns": 400_000, "encode_calls": 10, "removed": true}
        ]),
        "{results}"
    );

    let (mut without, _) = server(Fake::default());
    let results = rpc(&mut without, "profiler_results", json!({}));
    let text = results["result"]["structuredContent"].to_string();
    assert!(!text.contains("encode"), "{text}");
}

#[test]
fn the_audio_filter_time_reaches_the_client_only_for_filters() {
    let (mut with_filter, _) = server(Fake {
        results: Some(RESULTS_AUDIO_FILTER),
        ..Fake::default()
    });
    let results = rpc(&mut with_filter, "profiler_results", json!({}));
    let content = &results["result"]["structuredContent"];
    let plugin = &content["plugins"][0];
    for (key, value) in [
        ("audio_filter_ns", 1_333_333),
        ("audio_filter_max_ns", 400_000),
        ("audio_filter_calls", 30),
    ] {
        assert_eq!(plugin[key], value, "{key}: {results}");
    }
    let core = content["plugins"][1].as_object().expect("core");
    assert!(!core.contains_key("audio_filter_ns"), "{results}");
    let filter = &content["sources"][0];
    for (key, value) in [
        ("audio_filter_ns", 833_333),
        ("audio_filter_max_ns", 300_000),
        ("audio_filter_calls", 20),
    ] {
        assert_eq!(filter[key], value, "{key}: {results}");
    }

    let (mut without, _) = server(Fake::default());
    let results = rpc(&mut without, "profiler_results", json!({}));
    let text = results["result"]["structuredContent"].to_string();
    assert!(!text.contains("audio_filter"), "{text}");
}
