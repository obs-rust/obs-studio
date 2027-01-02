use super::*;

#[test]
fn canonical_source_signal_audio_data_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_signal_audio_data",
    )
    .unwrap();
    let name = "test_source_signal_audio_data";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    // The test compiles no copy of the walk: obs_source_output_audio() of
    // the real libobs reaches the hidden symbol (Rust in hybrid, the
    // original C in the reference).
    let selected = graph
        .select(&[("OS_LINUX".into(), true), ("OS_WINDOWS".into(), false)].into())
        .unwrap();
    assert!(
        matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
        if path == "test/cmocka/test_source_signal_audio_data.c")
    );
    assert!(selected.targets[name].definitions.is_empty());
    assert_eq!(selected.tests[name].target, name);
    let ported = fs::read_to_string(
        root.join("libobs/build/ported-source-sets/source-signal-audio-data.json"),
    )
    .unwrap();
    assert!(ported.contains("build/libobs.ported-source-signal-audio-data+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-signal-audio-data+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-signal-audio-data.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-signal-audio-data.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-audio-capture-callback-fields.c.h\""));
    let source = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    assert!(!source.contains("void source_signal_audio_data("));
    let step = "source_signal_audio_data";
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-source-source_signal_audio_data.txt"),
    )
    .unwrap();
    assert!(hidden.lines().any(|line| line == step));
    // Hidden, not exported: obs-internal.h declares it without EXPORT.
    for entry in fs::read_dir(root.join("libobs/cmake/rust-exports.d")).unwrap() {
        let text = fs::read_to_string(entry.unwrap().path()).unwrap();
        assert!(!text.lines().any(|line| line == step));
    }
}
