use super::*;

/// #6124: the unchanged happy-eyeballs C tests reach both implementations,
/// and the hybrid `obs-outputs` links the Rust staticlib.
#[test]
fn canonical_happy_eyeballs_is_registered() {
    use obs_build::validation::graph::{Graph, Source};

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let graph = Graph::load_fragments(
        &root.join("test/cmocka/build/test-graph.d"),
        &[
            "test_happy_eyeballs",
            "test_happy_eyeballs_c_reference",
            "test_happy_eyeballs_cloexec",
            "test_happy_eyeballs_cloexec_c_reference",
            "test_happy_eyeballs_gai_error",
            "test_happy_eyeballs_gai_error_c_reference",
        ],
    )
    .unwrap();

    for (name, source) in [
        ("test_happy_eyeballs", "test/cmocka/test_happy_eyeballs.c"),
        (
            "test_happy_eyeballs_cloexec",
            "test/cmocka/test_happy_eyeballs_cloexec.c",
        ),
        (
            "test_happy_eyeballs_gai_error",
            "test/cmocka/test_happy_eyeballs_gai_error.c",
        ),
    ] {
        let target = &graph.targets[name];
        assert!(
            matches!(&target.sources[..], [Source::Path(path)] if path == source),
            "{name} must compile the unchanged C test"
        );
        assert_eq!(graph.tests[name].target, name);
    }

    for name in [
        "test_happy_eyeballs_c_reference",
        "test_happy_eyeballs_cloexec_c_reference",
        "test_happy_eyeballs_gai_error_c_reference",
    ] {
        assert!(graph.targets.contains_key(name), "{name} missing");
        assert_eq!(graph.tests[name].target, name);
    }

    let cmake = fs::read_to_string(root.join("shared/happy-eyeballs/CMakeLists.txt")).unwrap();
    assert!(cmake.contains("add_library(happy-eyeballs-c-reference STATIC)"));
    assert!(cmake.contains("CRATES obs-happy-eyeballs-plugin"));
    assert!(cmake.contains(
        "target_link_libraries(happy-eyeballs INTERFACE obs_happy_eyeballs_plugin-static)"
    ));

    let plugin = fs::read_to_string(root.join("plugins/obs-outputs/CMakeLists.txt")).unwrap();
    assert!(plugin.contains("OBS::happy-eyeballs"));

    assert!(root.join("rust/obs-happy-eyeballs/Cargo.toml").is_file());
    assert!(
        root.join("rust/obs-happy-eyeballs-plugin/Cargo.toml")
            .is_file()
    );
}
