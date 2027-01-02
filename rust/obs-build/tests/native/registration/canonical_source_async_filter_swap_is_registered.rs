use super::*;

#[test]
fn canonical_source_async_filter_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_async_filter",
    )
    .unwrap();
    let name = "test_source_async_filter";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    // The test compiles no copy of the walks: the video thread and
    // obs_source_output_audio() of the real libobs reach the hidden symbols
    // (Rust in hybrid, the original C in the reference). The video walk
    // needs the OpenGL core, so only Linux selects it.
    let selected = graph
        .select(&[("OS_LINUX".into(), true), ("HAVE_OBS_OPENGL".into(), true)].into())
        .unwrap();
    assert!(
        matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
        if path == "test/cmocka/test_source_async_filter.c")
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
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/source-async-filter.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-source-async-filter+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-async-filter+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-async-filter.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-async-filter.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-async-filter-fields.c.h\""));
    // obs-source.c.h keeps no copy of the walks; the video caller is
    // filter_frame() in obs-source-async-tick.c.h (#5929), and the audio
    // callers are the input path and its seam.
    let source = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    let tick = fs::read_to_string(root.join("libobs/obs-source-async-tick.c.h")).unwrap();
    assert!(tick.contains("frame = filter_async_video(source, frame);"));
    let seam =
        fs::read_to_string(root.join("libobs/obs-source-audio-input-path-seam.c.h")).unwrap();
    assert!(seam.contains("return filter_async_audio(source, &source->audio_data);"));
    for walk in [
        "struct obs_source_frame *filter_async_video(obs_source_t *source",
        "struct obs_audio_data *filter_async_audio(obs_source_t *source",
    ] {
        assert!(!source.contains(walk), "{walk}");
    }
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-source-source_async_filter.txt"),
    )
    .unwrap();
    for walk in ["filter_async_video", "filter_async_audio"] {
        assert!(hidden.lines().any(|line| line == walk), "{walk}");
        // Hidden, not exported: obs-internal.h declares them without EXPORT.
        for entry in fs::read_dir(root.join("libobs/cmake/rust-exports.d")).unwrap() {
            let text = fs::read_to_string(entry.unwrap().path()).unwrap();
            assert!(!text.lines().any(|line| line == walk), "{walk}");
        }
    }
}
