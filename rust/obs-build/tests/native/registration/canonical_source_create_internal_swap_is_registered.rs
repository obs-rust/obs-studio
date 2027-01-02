use super::*;

#[test]
fn canonical_source_create_internal_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // Tier 2 is test_source_create_internal_state: it compiles no copy of
    // the C and reaches obs_source_create_internal() through the public
    // source constructors in the real libobs (Rust in hybrid, the original
    // C in the reference).
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_create_internal_state",
    )
    .unwrap();
    let name = "test_source_create_internal_state";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let selected = graph.select(&[(os.into(), true)].into()).unwrap();
        assert!(
            matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
            if path == "test/cmocka/test_source_create_internal_state.c")
        );
        assert_eq!(selected.tests[name].target, name);
    }
    let ported = fs::read_to_string(
        root.join("libobs/build/ported-source-sets/source-create-internal.json"),
    )
    .unwrap();
    assert!(ported.contains("build/libobs.ported-source-create-internal+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-create-internal+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-create-internal.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-create-internal.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-create-internal-fields.c.h\""));
    let original = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    assert!(!original.contains("static obs_source_t *obs_source_create_internal("));
    // The five public constructors moved to their own file (#6010).
    let constructors =
        fs::read_to_string(root.join("libobs/obs-source-public-constructors.c.h")).unwrap();
    assert_eq!(
        constructors
            .matches("return obs_source_create_internal_entry(")
            .count(),
        5
    );
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-source-source_create_internal.txt"),
    )
    .unwrap();
    assert_eq!(
        hidden
            .lines()
            .filter(|line| !line.starts_with('#'))
            .collect::<Vec<_>>(),
        ["obs_source_create_internal_entry"]
    );
}
