use super::*;

#[test]
fn canonical_source_push_to_enable_signal_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_push_to_enable_signal",
    )
    .unwrap();
    let name = "test_source_push_to_enable_signal";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    // Every platform. The test compiles no copy of the step: the real
    // setters of the real libobs reach it (Rust in hybrid, the original C in
    // the reference).
    for (linux, windows) in [(true, false), (false, true), (false, false)] {
        let selected = graph
            .select(&[("OS_LINUX".into(), linux), ("OS_WINDOWS".into(), windows)].into())
            .unwrap();
        assert!(
            matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
            if path == "test/cmocka/test_source_push_to_enable_signal.c")
        );
        assert!(selected.targets[name].definitions.is_empty());
        assert_eq!(selected.tests[name].target, name);
    }
    let ported = fs::read_to_string(
        root.join("libobs/build/ported-source-sets/source-push-to-enable-signal.json"),
    )
    .unwrap();
    assert!(ported.contains("build/libobs.ported-source-push-to-enable-signal+.h.c"));
    let group = fs::read_to_string(
        root.join("libobs/build/libobs.ported-source-push-to-enable-signal+.h.c"),
    )
    .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-push-to-enable-signal.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-push-to-enable-signal.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-push-to-enable-fields.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-enabled-setter-fields.c.h\""));
    let source = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    assert!(!source.contains("obs_source_push_to_enable_signal_changed("));
    assert!(!source.contains("source_signal_push_to_changed("));
    // The legacy Rust-static consumers take the step from the Rust library:
    // a second C definition would clash with it.
    let support =
        fs::read_to_string(root.join("test/cmocka/consolidated-link-support.cmake")).unwrap();
    assert!(!support.contains("obs-source-push-to-enable-signal.c.h"));
    // Hidden, not exported: obs-source-push-to-enable.h declares it without
    // EXPORT.
    let step = "obs_source_push_to_enable_signal_changed";
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-source-source_push_to_enable_signal.txt"),
    )
    .unwrap();
    assert_eq!(
        hidden
            .lines()
            .filter(|line| !line.starts_with('#'))
            .collect::<Vec<_>>(),
        [step]
    );
    for entry in fs::read_dir(root.join("libobs/cmake/rust-exports.d")).unwrap() {
        let text = fs::read_to_string(entry.unwrap().path()).unwrap();
        assert!(!text.lines().any(|line| line == step));
    }
}
