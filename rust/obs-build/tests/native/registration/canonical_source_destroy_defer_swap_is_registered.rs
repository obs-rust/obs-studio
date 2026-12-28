use super::*;

#[test]
fn canonical_source_destroy_defer_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // Tier 2 is test_source_destroy_defer_state: it compiles no copy of the
    // C and reaches obs_source_destroy_defer() through obs_source_release()
    // and the destruction thread in the real libobs (Rust in hybrid, the
    // original C in the reference).
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_destroy_defer_state",
    )
    .unwrap();
    let name = "test_source_destroy_defer_state";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let selected = graph.select(&[(os.into(), true)].into()).unwrap();
        assert!(
            matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
            if path == "test/cmocka/test_source_destroy_defer_state.c")
        );
        assert_eq!(selected.tests[name].target, name);
    }
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/source-destroy-defer.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-source-destroy-defer+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-destroy-defer+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-destroy-defer.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-destroy-defer.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-destroy-defer-fields.c.h\""));
    let original = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    assert!(!original.contains("void obs_source_destroy_defer(struct obs_source *source)\n{"));
    // obs_source_destroy()'s queue adapter names the export.
    let queue = fs::read_to_string(root.join("libobs/obs-source-destroy-fields.c.h")).unwrap();
    assert!(queue.contains("(os_task_t)obs_source_destroy_defer, source)"));
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-source-source_destroy_defer.txt"),
    )
    .unwrap();
    assert_eq!(
        hidden
            .lines()
            .filter(|line| !line.starts_with('#'))
            .collect::<Vec<_>>(),
        ["obs_source_destroy_defer"]
    );
}
