use super::*;

#[test]
fn canonical_source_audio_buffer_getters_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_audio_buffer_getters",
    )
    .unwrap();
    let name = "test_source_audio_buffer_getters";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let selected = graph.select(&[(os.into(), true)].into()).unwrap();
        // The unchanged test compiles no copy of the getters: it calls the
        // exported symbols of the real libobs (Rust in hybrid, the original C
        // in the reference).
        assert!(
            matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
            if path == "test/cmocka/test_source_audio_buffer_getters.c")
        );
        assert!(selected.targets[name].definitions.is_empty());
        assert_eq!(selected.tests[name].target, name);
    }
    let ported = fs::read_to_string(
        root.join("libobs/build/ported-source-sets/source-audio-buffer-getters.json"),
    )
    .unwrap();
    assert!(ported.contains("build/libobs.ported-source-audio-buffer-getters+.h.c"));
    let group = fs::read_to_string(
        root.join("libobs/build/libobs.ported-source-audio-buffer-getters+.h.c"),
    )
    .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-audio-buffer-getters.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-audio-buffer-getters.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-audio-buffers-fields.c.h\""));
    let exports = fs::read_to_string(
        root.join("libobs/cmake/rust-exports.d/obs-source-source_audio_buffer_getters.txt"),
    )
    .unwrap();
    assert_eq!(
        exports.lines().collect::<Vec<_>>(),
        ["obs_source_get_audio_timestamp", "obs_source_get_audio_mix"]
    );
}
