use super::*;

#[test]
fn canonical_source_filter_name_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // Tier 2 is test_source_copy_filters: it compiles no copy of the C and
    // reaches get_new_filter_name() and filter_compatible() through the real
    // libobs (Rust in hybrid, the original C in the reference).
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_copy_filters",
    )
    .unwrap();
    let name = "test_source_copy_filters";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let selected = graph.select(&[(os.into(), true)].into()).unwrap();
        assert!(
            matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
            if path == "test/cmocka/test_source_copy_filters.c")
        );
        assert_eq!(selected.tests[name].target, name);
    }
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/source-filter-name.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-source-filter-name+.h.c"));
    let group = fs::read_to_string(root.join("libobs/build/libobs.ported-source-filter-name+.h.c"))
        .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-filter-name.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-filter-name.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-filter-name-fields.c.h\""));
    let original = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    assert!(!original.contains("char *get_new_filter_name("));
    assert!(!original.contains("bool filter_compatible("));
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-source-source_filter_name.txt"),
    )
    .unwrap();
    assert_eq!(
        hidden
            .lines()
            .filter(|line| !line.starts_with('#'))
            .collect::<Vec<_>>(),
        ["filter_compatible", "get_new_filter_name"]
    );
}
