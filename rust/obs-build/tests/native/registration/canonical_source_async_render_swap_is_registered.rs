use super::*;

#[test]
fn canonical_source_async_render_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_async_render_video",
    )
    .unwrap();
    let name = "test_source_async_render_video";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    // The test compiles no copy of the draw: the video thread of the real
    // libobs reaches the hidden symbol (Rust in hybrid, the original C in
    // the reference) when it renders the source. The render needs the
    // OpenGL core, so only Linux selects it.
    let selected = graph
        .select(&[("OS_LINUX".into(), true), ("HAVE_OBS_OPENGL".into(), true)].into())
        .unwrap();
    assert!(
        matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
        if path == "test/cmocka/test_source_async_render_video.c")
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
        fs::read_to_string(root.join("libobs/build/ported-source-sets/source-async-render.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-source-async-render+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-async-render+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-async-render.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-async-render.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-async-render-fields.c.h\""));
    // obs-source.c.h keeps the declaration and no copy of the draw or its
    // steps; source_render_video()'s call is in
    // obs-source-video-render.c.h (#5962), and the skip wrapper's in
    // obs-source-draw-wrappers.c.h.
    let source = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    assert!(source.contains("void obs_source_render_async_video(obs_source_t *source);"));
    let caller = fs::read_to_string(root.join("libobs/obs-source-video-render.c.h")).unwrap();
    assert!(caller.contains("\t\tobs_source_render_async_video(source);"));
    let wrapper = fs::read_to_string(root.join("libobs/obs-source-draw-wrappers.c.h")).unwrap();
    assert!(wrapper.contains("\tobs_source_render_async_video(source);\n}"));
    for step in [
        "void obs_source_render_async_video(obs_source_t *source)\n{",
        "rotate_async_video(obs_source_t *source",
        "obs_source_draw_texture(struct obs_source *source",
    ] {
        assert!(!source.contains(step), "{step}");
    }
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-source-source_async_render.txt"),
    )
    .unwrap();
    let step = "obs_source_render_async_video";
    assert!(hidden.lines().any(|line| line == step));
    // Hidden, not exported: obs-source.c.h declares it without EXPORT.
    for entry in fs::read_dir(root.join("libobs/cmake/rust-exports.d")).unwrap() {
        let text = fs::read_to_string(entry.unwrap().path()).unwrap();
        assert!(!text.lines().any(|line| line == step));
    }
}
