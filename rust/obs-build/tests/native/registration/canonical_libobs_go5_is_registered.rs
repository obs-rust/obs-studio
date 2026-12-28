use super::*;
use obs_build::validation::graph::Graph;

#[test]
fn canonical_libobs_go5_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut raw: serde_json::Value = obs_build::validation::graph::Graph::read_fragments_value(
        &root.join("test/cmocka/build/test-graph.d"),
        &["test_image_file", "test_obs_outputs_net_if_host"],
    )
    .unwrap();
    let name = "test_image_file";
    assert_eq!(
        raw["targets"][name],
        serde_json::json!({
            "sources": ["test/cmocka/test_image_file.c"],
            "definitions": ["IMAGE_FILE_DATA_DIR=\"${source}/test/cmocka/data\""],
            "libraries": ["OBS::libobs", "OBS::native-test-cmocka",
                {"name": "OBS::w32-pthreads", "requires": "OS_WINDOWS"}]
        })
    );
    assert_eq!(
        raw["tests"][name],
        serde_json::json!({"target": name, "suite": "core"})
    );
    let fragment = fs::read_to_string(root.join("test/cmocka/tests.d/test_image_file.cmake"))
        .unwrap_or_default();
    assert!(!fragment.contains("add_executable("));
    assert!(!fragment.contains("add_test("));
    for section in ["targets", "tests"] {
        raw[section]
            .as_object_mut()
            .unwrap()
            .retain(|key, _| key == name);
    }
    let graph = Graph::parse(&raw.to_string()).unwrap();
    for os in [
        "OS_LINUX",
        "OS_WINDOWS",
        "OS_MACOS",
        "OS_FREEBSD",
        "OS_OPENBSD",
    ] {
        let facts = [(os.into(), true)].into();
        let selected = graph.select(&facts).unwrap();
        assert!(selected.targets.contains_key(name), "{os}");
        assert!(selected.tests.contains_key(name), "{os}");
    }
}

#[test]
fn canonical_libobs_go5_net_if_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut raw: serde_json::Value = obs_build::validation::graph::Graph::read_fragments_value(
        &root.join("test/cmocka/build/test-graph.d"),
        &["test_image_file", "test_obs_outputs_net_if_host"],
    )
    .unwrap();
    let name = "test_obs_outputs_net_if_host";
    assert_eq!(
        raw["targets"][name],
        serde_json::json!({
            "sources": ["test/cmocka/test_obs_outputs_net_if_host.c"],
            "requires": {"not": "OS_WINDOWS"},
            "includes": [".", "plugins/obs-outputs/hosts/posix"],
            "libraries": ["OBS::libobs", "OBS::native-test-cmocka"],
            "watch_inputs": ["plugins/obs-outputs/build/obs-outputs-net-if-host-posix.pch.h", "plugins/obs-outputs/build/obs-outputs-net-if.pch.h", "plugins/obs-outputs/hosts/posix/net-if-os.h", "plugins/obs-outputs/net-if-host-posix.c.h", "plugins/obs-outputs/net-if-host.h", "plugins/obs-outputs/net-if.c.h", "plugins/obs-outputs/net-if.h"]
        })
    );
    assert_eq!(
        raw["tests"][name],
        serde_json::json!({
            "target": name, "suite": "core", "requires": {"not": "OS_WINDOWS"}
        })
    );
    let fragment = fs::read_to_string(root.join(format!("test/cmocka/tests.d/{name}.cmake")))
        .unwrap_or_default();
    assert!(!fragment.contains("add_executable("));
    assert!(!fragment.contains("add_test("));
    for section in ["targets", "tests"] {
        raw[section]
            .as_object_mut()
            .unwrap()
            .retain(|key, _| key == name);
    }
    let graph = Graph::parse(&raw.to_string()).unwrap();
    for os in [
        "OS_LINUX",
        "OS_WINDOWS",
        "OS_MACOS",
        "OS_FREEBSD",
        "OS_OPENBSD",
    ] {
        let facts = [("OS_WINDOWS".into(), os == "OS_WINDOWS")].into();
        let selected = graph.select(&facts).unwrap();
        assert_eq!(
            selected.targets.contains_key(name),
            os != "OS_WINDOWS",
            "{os}"
        );
        assert_eq!(
            selected.tests.contains_key(name),
            os != "OS_WINDOWS",
            "{os}"
        );
    }
}
