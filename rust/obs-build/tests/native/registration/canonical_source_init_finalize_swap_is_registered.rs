use super::*;

#[test]
fn canonical_source_init_finalize_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // Tier 2 is test_source_init_finalize_state: it compiles no copy of the
    // C and reaches obs_source_init_finalize() through the source and scene
    // constructors in the real libobs (Rust in hybrid, the original C in the
    // reference).
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_init_finalize_state",
    )
    .unwrap();
    let name = "test_source_init_finalize_state";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let selected = graph.select(&[(os.into(), true)].into()).unwrap();
        assert!(
            matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
            if path == "test/cmocka/test_source_init_finalize_state.c")
        );
        assert_eq!(selected.tests[name].target, name);
    }
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/source-init-finalize.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-source-init-finalize+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-init-finalize+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-init-finalize.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-init-finalize.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-init-finalize-fields.c.h\""));
    let original = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    assert!(!original.contains("static void obs_source_init_finalize("));
    // The caller, obs_source_create_internal(), moved to its own file (#5994).
    let caller = fs::read_to_string(root.join("libobs/obs-source-create-internal.c.h")).unwrap();
    assert!(caller.contains("\tobs_source_create_internal_finalize(source, canvas);"));
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-source-source_init_finalize.txt"),
    )
    .unwrap();
    assert_eq!(
        hidden
            .lines()
            .filter(|line| !line.starts_with('#'))
            .collect::<Vec<_>>(),
        ["obs_source_create_internal_finalize"]
    );
}
