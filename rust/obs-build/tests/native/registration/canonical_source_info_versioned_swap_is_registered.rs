use super::*;

#[test]
fn canonical_source_info_versioned_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // Tier 2 is test_source_info_versioned: it compiles no copy of the C and
    // reaches get_source_info2() through obs_register_source() and
    // obs_enable_source_type() directly in the real libobs (Rust in hybrid,
    // the original C in the reference).
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_info_versioned",
    )
    .unwrap();
    let name = "test_source_info_versioned";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let selected = graph.select(&[(os.into(), true)].into()).unwrap();
        assert!(
            matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
            if path == "test/cmocka/test_source_info_versioned.c")
        );
        assert_eq!(selected.tests[name].target, name);
    }
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/source-info-versioned.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-source-info-versioned+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-info-versioned+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-info-versioned.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-info-versioned.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-info-lookup-fields.c.h\""));
    let original = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    assert!(!original.contains("*get_source_info2(const char *unversioned_id, uint32_t ver)\n{"));
    assert!(!original.contains("void obs_enable_source_type(const char *name, bool enable)\n{"));
    let lines = |path: &str| -> Vec<String> {
        fs::read_to_string(root.join(path))
            .unwrap()
            .lines()
            .filter(|line| !line.starts_with('#'))
            .map(str::to_owned)
            .collect()
    };
    assert_eq!(
        lines("libobs/cmake/rust-hidden.d/obs-source-source_info_versioned.txt"),
        ["get_source_info2"]
    );
    assert_eq!(
        lines("libobs/cmake/rust-exports.d/obs-source-source_info_versioned.txt"),
        ["obs_enable_source_type"]
    );
}
