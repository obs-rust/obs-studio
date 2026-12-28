use super::*;

#[test]
fn canonical_source_video_render_draws_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_video_render_draws",
    )
    .unwrap();
    let name = "test_source_video_render_draws";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    // The test compiles no copy of the draws: obs_source_video_render() of
    // the real libobs reaches the hidden symbols (Rust in hybrid, the
    // original C in the reference) in the graphics context. The render
    // needs the OpenGL core, so only Linux selects it.
    let selected = graph
        .select(&[("OS_LINUX".into(), true), ("HAVE_OBS_OPENGL".into(), true)].into())
        .unwrap();
    assert!(
        matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
        if path == "test/cmocka/test_source_video_render_draws.c")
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
        root.join("libobs/build/ported-source-sets/source-video-render-draws.json"),
    )
    .unwrap();
    assert!(ported.contains("build/libobs.ported-source-video-render-draws+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-video-render-draws+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-video-render-draws.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-video-render-draws.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-video-render-draws-fields.c.h\""));
    // obs-source.c.h keeps no copy of the draws; the skip wrapper in
    // obs-source-draw-wrappers.c.h calls the export.
    let source = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    for step in [
        "obs_source_render_filters(obs_source_t *source)\n{",
        "obs_source_main_render(obs_source_t *source)\n{",
    ] {
        assert!(!source.contains(step), "{step}");
    }
    let wrapper = fs::read_to_string(root.join("libobs/obs-source-draw-wrappers.c.h")).unwrap();
    assert!(wrapper.contains("\tobs_source_video_render_main_render(source);\n"));
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-source-source_video_render_draws.txt"),
    )
    .unwrap();
    let steps = [
        "obs_source_video_render_render_filters",
        "obs_source_video_render_main_render",
    ];
    assert_eq!(
        hidden
            .lines()
            .filter(|line| !line.starts_with('#'))
            .collect::<Vec<_>>(),
        steps
    );
    // Hidden, not exported: neither has EXPORT.
    for entry in fs::read_dir(root.join("libobs/cmake/rust-exports.d")).unwrap() {
        let text = fs::read_to_string(entry.unwrap().path()).unwrap();
        for step in steps {
            assert!(!text.lines().any(|line| line == step), "{step}");
        }
    }
}
