use super::*;

#[test]
fn canonical_source_missing_files_getter_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_missing_files_getter",
    )
    .unwrap();
    let name = "test_source_missing_files_getter";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let selected = graph.select(&[(os.into(), true)].into()).unwrap();
        assert!(
            matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
            if path == "test/cmocka/test_source_missing_files_getter.c")
        );
        assert_eq!(selected.tests[name].target, name);
    }
    let ported = fs::read_to_string(
        root.join("libobs/build/ported-source-sets/source-missing-files-getter.json"),
    )
    .unwrap();
    assert!(ported.contains("build/libobs.ported-source-missing-files-getter+.h.c"));
    let group = fs::read_to_string(
        root.join("libobs/build/libobs.ported-source-missing-files-getter+.h.c"),
    )
    .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-missing-files-getter.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-missing-files-getter.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-missing-files-getter-fields.c.h\""));
}
