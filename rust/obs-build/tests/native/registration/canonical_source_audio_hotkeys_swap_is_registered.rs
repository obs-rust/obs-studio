use super::*;

#[test]
fn canonical_source_audio_hotkeys_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_audio_hotkeys",
    )
    .unwrap();
    let name = "test_source_audio_hotkeys";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    // Linux only, like test_source_push_hotkeys.
    let selected = graph.select(&[("OS_LINUX".into(), true)].into()).unwrap();
    // The test compiles no copy of the C: it creates sources through the
    // real libobs (Rust in hybrid, the original C in the reference).
    assert!(
        matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
        if path == "test/cmocka/test_source_audio_hotkeys.c")
    );
    assert!(selected.targets[name].definitions.is_empty());
    assert_eq!(selected.tests[name].target, name);
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/source-audio-hotkeys.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-source-audio-hotkeys+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-audio-hotkeys+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-audio-hotkeys.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-audio-hotkeys.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-audio-hotkeys-fields.c.h\""));
    // Not declared in any header, never EXPORT: hidden, never exported.
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-source-source_audio_hotkeys.txt"),
    )
    .unwrap();
    assert_eq!(
        hidden
            .lines()
            .filter(|line| !line.starts_with('#'))
            .collect::<Vec<_>>(),
        ["obs_source_init_audio_hotkeys"]
    );
    assert!(
        !root
            .join("libobs/cmake/rust-exports.d/obs-source-source_audio_hotkeys.txt")
            .exists()
    );
}
