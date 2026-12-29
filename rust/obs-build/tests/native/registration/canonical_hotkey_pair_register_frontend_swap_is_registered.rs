use super::*;

#[test]
fn canonical_hotkey_pair_register_frontend_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_hotkey_pair_register_frontend",
    )
    .unwrap();
    let name = "test_hotkey_pair_register_frontend";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let selected = graph.select(&[(os.into(), true)].into()).unwrap();
        // The unchanged characterization compiles no copy of the wrapper: it
        // calls the exported symbol of the real libobs (Rust in hybrid, the
        // original C in the reference).
        assert!(
            matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
            if path == "test/cmocka/test_hotkey_pair_register_frontend.c")
        );
        assert_eq!(selected.tests[name].target, name);
    }
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-hotkey-pair-register+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-hotkey-pair-register-frontend.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-hotkey-pair-register-frontend.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-hotkey-pair-register-fields.c.h\""));
    let exports =
        fs::read_to_string(root.join("libobs/cmake/rust-exports.d/obs-hotkey-pair_register.txt"))
            .unwrap();
    assert!(
        exports
            .lines()
            .any(|line| line == "obs_hotkey_pair_register_frontend")
    );
}
