use super::*;

#[test]
fn canonical_source_reorder_filter_targets_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // Tier 2 is test_source_reorder_filter_targets: it compiles no copy of
    // the C and reaches the retarget through obs_source_filter_set_index()
    // and obs_source_filter_set_order() in the real libobs (Rust in hybrid,
    // the original C in the reference).
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_reorder_filter_targets",
    )
    .unwrap();
    let name = "test_source_reorder_filter_targets";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let selected = graph.select(&[(os.into(), true)].into()).unwrap();
        assert!(
            matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
            if path == "test/cmocka/test_source_reorder_filter_targets.c")
        );
        assert!(selected.targets[name].definitions.is_empty());
        assert_eq!(selected.tests[name].target, name);
    }
    let ported = fs::read_to_string(
        root.join("libobs/build/ported-source-sets/source-reorder-filter-targets.json"),
    )
    .unwrap();
    assert!(ported.contains("build/libobs.ported-source-reorder-filter-targets+.h.c"));
    let group = fs::read_to_string(
        root.join("libobs/build/libobs.ported-source-reorder-filter-targets+.h.c"),
    )
    .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-reorder-filter-targets.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-reorder-filter-targets.c.h\""));
    // The shim writes through the set-order adapters.
    assert!(hybrid.contains("#include \"libobs/obs-source-filter-set-order-fields.c.h\""));
    let original = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    assert!(!original.contains("void reorder_filter_targets(obs_source_t *source)\n{"));
    let hidden: Vec<String> = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-source-source_reorder_filter_targets.txt"),
    )
    .unwrap()
    .lines()
    .filter(|line| !line.starts_with('#'))
    .map(str::to_owned)
    .collect();
    assert_eq!(hidden, ["reorder_filter_targets"]);
}
