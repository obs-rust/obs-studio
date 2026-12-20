use super::*;
use obs_build::validation::graph::Graph;

const CASES: [&str; 3] = [
    "test_pipewire_camera_unplug",
    "test_pipewire_cursor_hdr",
    "test_v4l2_vmic_server",
];

#[test]
fn canonical_private_capture_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let graph = Graph::load(&root.join("test/cmocka/build/test-graph.d")).unwrap();
    let raw: serde_json::Value = obs_build::validation::graph::Graph::read_value(
        &root.join("test/cmocka/build/test-graph.d"),
    )
    .unwrap();
    // GCC C-reference replay failed packed_rows twice in ten runs: the
    // unchanged fixture checks after 15 output frames, before capture is ready.
    // Keep its original CMake coverage until that timing race is addressed.
    let deferred = "test_pipewire_screencast_shm";
    assert!(!graph.targets.contains_key(deferred));
    assert!(!graph.tests.contains_key(deferred));
    let fragment = fs::read_to_string(root.join(format!("test/cmocka/tests.d/{deferred}.cmake")))
        .unwrap_or_default();
    assert!(fragment.contains("add_executable("));
    assert!(fragment.contains("add_test("));
    assert!(!fragment.contains("test-graph.d"));
    let wanted = expected();
    for section in ["targets", "tests"] {
        for name in CASES {
            assert_eq!(
                raw[section][name], wanted[section][name],
                "{section}/{name}"
            );
        }
    }
    for name in CASES {
        assert!(graph.targets.contains_key(name), "missing target {name}");
        assert!(graph.tests.contains_key(name), "missing test {name}");
        let fragment = fs::read_to_string(root.join(format!("test/cmocka/tests.d/{name}.cmake")))
            .unwrap_or_default();
        if !fragment.is_empty() {
            assert!(fragment.contains("test-graph.d"));
        }
        assert!(!fragment.contains("add_executable("), "{name}");
        assert!(!fragment.contains("add_test("), "{name}");
    }
}

#[test]
fn canonical_private_capture_optional_owner() {
    let graph = Graph::parse(r#"{"schema":1,"targets":{"camera":{"sources":["test.c"],"requires":"HAVE_PIPEWIRE_CAMERA_TEST_OWNER"}},"tests":{"camera":{"target":"camera","requires":"HAVE_PIPEWIRE_CAMERA_TEST_OWNER"}}}"#).unwrap();
    assert!(
        graph
            .select(&Default::default())
            .unwrap()
            .targets
            .is_empty()
    );
}

fn expected() -> serde_json::Value {
    serde_json::from_str(include_str!("private_capture_expected.json")).unwrap()
}

#[test]
fn canonical_private_capture_guards() {
    let graph = Graph::parse(&expected().to_string()).unwrap();
    for linux in [false, true] {
        for owner in [None, Some(false), Some(true)] {
            for display in [None, Some(false), Some(true)] {
                let mut facts = std::collections::BTreeMap::from([("OS_LINUX".into(), linux)]);
                if let Some(value) = owner {
                    facts.insert("HAVE_PIPEWIRE_CAMERA_TEST_OWNER".into(), value);
                }
                if let Some(value) = display {
                    facts.insert("HAVE_X11_DISPLAY".into(), value);
                }
                if let Some(value) = owner {
                    facts.insert("HAVE_V4L2_VMIC_TEST_OWNER".into(), value);
                }
                let selected = graph.select(&facts).unwrap();
                let count = if linux && owner == Some(true) {
                    if display == Some(true) { 3 } else { 1 }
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
fn canonical_private_capture_cmake_unavailable() {
    let root = dunce::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    let directory = tempfile::tempdir().unwrap();
    fs::write(directory.path().join("graph.json"), expected().to_string()).unwrap();
    fs::write(
        directory.path().join("CMakeLists.txt"),
        format!(
            r#"cmake_minimum_required(VERSION 3.28)
project(camera-unavailable NONE)
enable_testing()
option(OS_LINUX "Linux" ON)
set(HAVE_X11_DISPLAY TRUE)
include("{root}/test/cmocka/native-test-graph.cmake")
obs_native_test_graph("${{CMAKE_CURRENT_SOURCE_DIR}}/graph.json" "{root}")
"#,
            root = root.to_string_lossy().replace('\\', "/")
        ),
    )
    .unwrap();
    for (name, options) in [
        ("no-owner", vec![]),
        ("no-daemons", vec!["-DHAVE_PIPEWIRE_CAMERA_TEST_OWNER=OFF"]),
        ("windows", vec!["-DOS_LINUX=OFF", "-DOS_WINDOWS=ON"]),
        ("macos", vec!["-DOS_LINUX=OFF", "-DOS_MACOS=ON"]),
    ] {
        let output = directory.path().join(name);
        let result = std::process::Command::new("cmake")
            .arg("-S")
            .arg(directory.path())
            .arg("-B")
            .arg(&output)
            .args(options)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        let result = std::process::Command::new("ctest")
            .arg("--test-dir")
            .arg(output)
            .arg("--show-only=json-v1")
            .output()
            .unwrap();
        assert!(result.status.success());
        let inventory: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert!(inventory["tests"].as_array().unwrap().is_empty());
    }
}

#[cfg(all(feature = "libobs-integration", target_os = "linux"))]
#[path = "support/private_capture_runtime.rs"]
mod runtime;
