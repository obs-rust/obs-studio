use super::*;

#[test]
fn canonical_source_owners_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // Tier 2 is test_source_owner_registry: it compiles no copy of the C and
    // reaches the registry through obs_register_source_owner(),
    // obs_source_get_owner_mod_name() and obs_shutdown() in the real libobs
    // (Rust in hybrid, the original C in the reference).
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_owner_registry",
    )
    .unwrap();
    let name = "test_source_owner_registry";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let selected = graph.select(&[(os.into(), true)].into()).unwrap();
        assert!(
            matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
            if path == "test/cmocka/test_source_owner_registry.c")
        );
        assert_eq!(selected.tests[name].target, name);
    }
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/source-owners.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-source-owners+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-owners+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-source-owners.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-owners.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-owners-fields.c.h\""));
    let original = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    assert!(
        !original
            .contains("void obs_register_source_owner(const char *type_id, const char *owner)\n{")
    );
    assert!(!original.contains("*obs_source_get_owner_mod_name(const obs_source_t *source)\n{"));
    let lines = |path: &str| -> Vec<String> {
        fs::read_to_string(root.join(path))
            .unwrap()
            .lines()
            .filter(|line| !line.starts_with('#'))
            .map(str::to_owned)
            .collect()
    };
    assert_eq!(
        lines("libobs/cmake/rust-hidden.d/obs-source-source_owners.txt"),
        ["obs_source_get_registered_owner", "obs_source_owners_free"]
    );
    assert_eq!(
        lines("libobs/cmake/rust-exports.d/obs-source-source_owners.txt"),
        ["obs_register_source_owner", "obs_source_get_owner_mod_name"]
    );
}
