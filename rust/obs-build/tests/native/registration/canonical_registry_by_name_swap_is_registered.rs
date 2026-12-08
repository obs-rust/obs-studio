use super::*;

#[test]
fn canonical_registry_by_name_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load(&root.join("test/cmocka/build/test-graph.d")).unwrap();
    let name = "test_registry_by_name";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let selected = graph.select(&[(os.into(), true)].into()).unwrap();
        // The unchanged characterization keeps calling the exported symbols
        // through real libobs (Rust in hybrid, original C in C reference).
        assert!(
            matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
            if path == "test/cmocka/test_registry_by_name.c")
        );
        assert!(selected.targets[name].definitions.is_empty());
        assert_eq!(selected.tests[name].target, name);
    }

    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/registry-by-name.json"))
            .unwrap();
    assert!(ported.contains("\"build/libobs.ported-registry-by-name+.h.c\""));

    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-registry-by-name+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-registry-by-name.c.h\""));

    let core = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!core.contains("#include \"libobs/obs-registry-by-name.c.h\""));
    assert!(core.contains("#include \"libobs/obs-registry-by-name-fields.c.h\""));

    let exports =
        fs::read_to_string(root.join("libobs/cmake/rust-exports.d/obs-core-registry_by_name.txt"))
            .unwrap();
    assert_eq!(
        exports.lines().collect::<Vec<_>>(),
        [
            "obs_get_encoder_by_name",
            "obs_get_output_by_name",
            "obs_get_service_by_name",
        ]
    );
}
