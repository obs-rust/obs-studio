use super::*;
use obs_build::validation::graph::Graph;

#[cfg(all(feature = "libobs-integration", target_os = "linux"))]
#[path = "support/plugin_sdk_headless_runtime.rs"]
mod runtime;

const CASES: [&str; 2] = ["test_pipewire_frame_layout", "test_pulse_default_retry"];

fn requirement(name: &str) -> serde_json::Value {
    let (plugin, sdk) = if name == CASES[0] {
        ("HAVE_OBS_PIPEWIRE", "HAVE_PIPEWIRE_FRAME_LAYOUT_SDK")
    } else {
        ("HAVE_OBS_PULSEAUDIO", "HAVE_PULSE_DEFAULT_RETRY_SDK")
    };
    serde_json::json!({"all": ["OS_LINUX", plugin, sdk]})
}

#[test]
fn canonical_plugin_sdk_headless_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let raw: serde_json::Value = obs_build::validation::graph::Graph::read_fragments_value(
        &root.join("test/cmocka/build/test-graph.d"),
        &["test_pipewire_frame_layout", "test_pulse_default_retry"],
    )
    .unwrap();
    for name in CASES {
        assert_eq!(raw["targets"][name], expected_target(name), "{name}");
        let mut expected = serde_json::json!({"target": name, "requires": requirement(name)});
        if name == CASES[1] {
            expected["timeout_seconds"] = 10.into();
        }
        assert_eq!(raw["tests"][name], expected, "{name}");
        let fragment = fs::read_to_string(root.join(format!("test/cmocka/tests.d/{name}.cmake")))
            .unwrap_or_default();
        assert!(!fragment.contains("add_executable("));
        assert!(!fragment.contains("add_test("));
    }
}

fn expected_target(name: &str) -> serde_json::Value {
    let plugin = if name == CASES[0] {
        "linux-pipewire"
    } else {
        "linux-pulseaudio"
    };
    let mut target = serde_json::json!({
        "sources": [format!("test/cmocka/{name}.c")],
        "includes": [".", format!("plugins/{plugin}")],
        "watch_inputs": [format!("plugins/{plugin}/build/{plugin}-nix.pch.h")],
        "libraries": ["OBS::libobs", if name == CASES[0] { "PipeWire::PipeWire" } else { "PulseAudio::PulseAudio" }, "OBS::native-test-cmocka"],
        "requires": requirement(name)
    });
    if name == CASES[0] {
        target["sources"].as_array_mut().unwrap().extend([
            "plugins/linux-pipewire/formats.c.h".into(),
            "plugins/linux-pipewire/frame-layout.c.h".into(),
        ]);
        target["includes"]
            .as_array_mut()
            .unwrap()
            .push("deps/glad/include".into());
        target["header_packages"] = serde_json::json!(["libdrm", "gio-2.0"]);
        target["libraries"]
            .as_array_mut()
            .unwrap()
            .insert(1, "OBS::pipewire-helpers".into());
    } else {
        target["sources"].as_array_mut().unwrap().extend([
            "plugins/linux-pulseaudio/pulse-reconnect.c.h".into(),
            "plugins/linux-pulseaudio/pulse-timing.c.h".into(),
        ]);
        target["link_options"] = serde_json::json!([
            "-Wl,--wrap=obs_weak_source_addref,--wrap=obs_weak_source_release,--wrap=obs_weak_source_get_source",
            "-Wl,--wrap=obs_obj_get_data,--wrap=obs_source_release,--wrap=obs_queue_task",
            "-Wl,--wrap=obs_source_set_async_compensation"
        ]);
    }
    target
}

#[test]
fn canonical_plugin_sdk_headless_guards() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragments(
        &root.join("test/cmocka/build/test-graph.d"),
        &["test_pipewire_frame_layout", "test_pulse_default_retry"],
    )
    .unwrap();
    graph
        .targets
        .retain(|name, _| CASES.contains(&name.as_str()));
    graph.tests.retain(|name, _| CASES.contains(&name.as_str()));
    assert_eq!(graph.targets.len(), CASES.len());
    for linux in [false, true] {
        for plugin in [false, true] {
            for sdk in [false, true] {
                let facts = [
                    ("OS_LINUX".into(), linux),
                    ("HAVE_OBS_PIPEWIRE".into(), plugin),
                    ("HAVE_OBS_PULSEAUDIO".into(), plugin),
                    ("HAVE_PIPEWIRE_FRAME_LAYOUT_SDK".into(), sdk),
                    ("HAVE_PULSE_DEFAULT_RETRY_SDK".into(), sdk),
                ]
                .into();
                let selected = graph.select(&facts).unwrap();
                let count = if linux && plugin && sdk {
                    CASES.len()
                } else {
                    0
                };
                assert_eq!(selected.targets.len(), count);
                assert_eq!(selected.tests.len(), count);
            }
        }
    }
}

#[test]
fn canonical_plugin_sdk_unavailable_hosts_configure_without_packages() {
    let root = dunce::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    let directory = tempfile::tempdir().unwrap();
    let raw: serde_json::Value = obs_build::validation::graph::Graph::read_fragments_value(
        &root.join("test/cmocka/build/test-graph.d"),
        &["test_pipewire_frame_layout", "test_pulse_default_retry"],
    )
    .unwrap();
    let mut selected = serde_json::json!({"schema": 1, "targets": {}, "tests": {}});
    for section in ["targets", "tests"] {
        for name in CASES {
            selected[section][name] = raw[section][name].clone();
        }
    }
    fs::write(directory.path().join("graph.json"), selected.to_string()).unwrap();
    let source = root.to_string_lossy().replace('\\', "/");
    fs::write(
        directory.path().join("CMakeLists.txt"),
        format!(
            r#"cmake_minimum_required(VERSION 3.28)
project(no-plugin-sdk NONE)
enable_testing()
set(CMAKE_DISABLE_FIND_PACKAGE_PulseAudio TRUE)
set(CMAKE_DISABLE_FIND_PACKAGE_PipeWire TRUE)
set(CMAKE_DISABLE_FIND_PACKAGE_PkgConfig TRUE)
include("{source}/test/cmocka/tests.d/test_pulse_default_retry.cmake" OPTIONAL)
include("{source}/test/cmocka/tests.d/test_pipewire_frame_layout.cmake" OPTIONAL)
set(HAVE_OBS_PULSEAUDIO FALSE)
set(HAVE_OBS_PIPEWIRE FALSE)
include("{source}/test/cmocka/native-test-graph.cmake")
obs_native_test_graph("${{CMAKE_CURRENT_SOURCE_DIR}}/graph.json" "{source}")
if(TARGET test_pulse_default_retry OR TARGET test_pipewire_frame_layout)
  message(FATAL_ERROR "Unavailable owning plugin selected a test")
endif()
"#
        ),
    )
    .unwrap();
    for linux in ["OFF", "ON"] {
        let output = std::process::Command::new("cmake")
            .arg("-S")
            .arg(directory.path())
            .arg("-B")
            .arg(directory.path().join(linux))
            .arg(format!("-DOS_LINUX={linux}"))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
