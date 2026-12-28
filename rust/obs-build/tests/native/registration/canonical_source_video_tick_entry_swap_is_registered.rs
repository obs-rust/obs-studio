use super::*;

#[test]
fn canonical_source_video_tick_entry_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_video_tick_entry",
    )
    .unwrap();
    let name = "test_source_video_tick_entry";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    // The test compiles no copy of the tick: the video thread of the real
    // libobs reaches the hidden symbol (Rust in hybrid, the original C in
    // the reference). The tick needs the OpenGL core, so only Linux
    // selects it.
    let selected = graph
        .select(&[("OS_LINUX".into(), true), ("HAVE_OBS_OPENGL".into(), true)].into())
        .unwrap();
    assert!(
        matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
        if path == "test/cmocka/test_source_video_tick_entry.c")
    );
    assert!(selected.targets[name].definitions.is_empty());
    assert_eq!(selected.tests[name].target, name);
    for os in ["OS_MACOS", "OS_WINDOWS"] {
        let facts = [
            (os.into(), true),
            ("OS_LINUX".into(), false),
            ("HAVE_OBS_OPENGL".into(), true),
        ];
        let selected = graph.select(&facts.into()).unwrap();
        assert!(selected.targets.is_empty(), "{os}");
    }
    let ported = fs::read_to_string(
        root.join("libobs/build/ported-source-sets/source-video-tick-entry.json"),
    )
    .unwrap();
    assert!(ported.contains("build/libobs.ported-source-video-tick-entry+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-video-tick-entry+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-video-tick-entry.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-video-tick-entry.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-video-tick-entry-fields.c.h\""));
    // obs-source.c.h keeps no copy of the tick.
    let source = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    assert!(!source.contains("void obs_source_video_tick(obs_source_t *source, float seconds)\n{"));
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-source-source_video_tick_entry.txt"),
    )
    .unwrap();
    let step = "obs_source_video_tick";
    assert_eq!(
        hidden
            .lines()
            .filter(|line| !line.starts_with('#'))
            .collect::<Vec<_>>(),
        [step]
    );
    // Hidden, not exported: obs-internal.h declares it without EXPORT.
    for entry in fs::read_dir(root.join("libobs/cmake/rust-exports.d")).unwrap() {
        let text = fs::read_to_string(entry.unwrap().path()).unwrap();
        assert!(!text.lines().any(|line| line == step));
    }
}
