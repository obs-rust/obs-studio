use super::*;

#[test]
fn canonical_source_weak_refs_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_weak_refs",
    )
    .unwrap();
    let name = "test_source_weak_refs";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let selected = graph.select(&[(os.into(), true)].into()).unwrap();
        assert!(
            matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
            if path == "test/cmocka/test_source_weak_refs.c")
        );
        assert_eq!(selected.tests[name].target, name);
    }
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/source-weak-refs.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-source-weak-refs+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-weak-refs+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-source-weak-refs.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-weak-refs.c.h\""));
    // Counted on the shared control block (#7689), without an adapter.
    assert!(!hybrid.contains("#include \"libobs/obs-source-weak-refs-fields.c.h\""));
}
