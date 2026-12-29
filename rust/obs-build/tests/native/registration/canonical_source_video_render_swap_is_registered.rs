use super::*;

#[test]
fn canonical_source_video_render_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_video_render",
    )
    .unwrap();
    let name = "test_source_video_render";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    // The test compiles no copy of the C: it calls the exported function of
    // the real libobs (Rust in hybrid, the original C in the reference) in
    // the graphics context. The render needs the OpenGL core, so only Linux
    // selects it.
    let selected = graph
        .select(&[("OS_LINUX".into(), true), ("HAVE_OBS_OPENGL".into(), true)].into())
        .unwrap();
    assert!(
        matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
        if path == "test/cmocka/test_source_video_render.c")
    );
    assert!(selected.targets[name].definitions.is_empty());
    assert_eq!(selected.tests[name].target, name);
    let selected = graph
        .select(&[("OS_LINUX".into(), true), ("HAVE_OBS_OPENGL".into(), false)].into())
        .unwrap();
    assert!(!selected.targets.contains_key(name));
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/source-video-render.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-source-video-render+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-video-render+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-video-render.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-video-render.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-video-render-fields.c.h\""));
    // The two hidden draw wrappers moved with their draws into
    // obs-source-video-render-draws.c.h (#5972); obs-source.c.h keeps no
    // copy of them, the render or its steps.
    let draws = fs::read_to_string(root.join("libobs/obs-source-video-render-draws.c.h")).unwrap();
    assert!(draws.contains("void obs_source_video_render_render_filters(obs_source_t *source)\n{"));
    assert!(draws.contains("void obs_source_video_render_main_render(obs_source_t *source)\n{"));
    let source = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    for wrapper in [
        "void obs_source_video_render_render_filters(obs_source_t *source)\n{",
        "void obs_source_video_render_main_render(obs_source_t *source)\n{",
    ] {
        assert!(!source.contains(wrapper), "{wrapper}");
    }
    for step in [
        "void obs_source_video_render(obs_source_t *source)\n{",
        "source_render_video(obs_source_t *source)",
        "source_draw_route(obs_source_t *source)",
        "get_type_format(enum obs_source_type type)",
    ] {
        assert!(!source.contains(step), "{step}");
    }
    let exports = fs::read_to_string(
        root.join("libobs/cmake/rust-exports.d/obs-source-source_video_render.txt"),
    )
    .unwrap();
    assert_eq!(
        exports.lines().collect::<Vec<_>>(),
        ["obs_source_video_render"]
    );
}
