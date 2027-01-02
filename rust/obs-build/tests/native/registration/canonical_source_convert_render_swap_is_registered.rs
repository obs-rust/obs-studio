use super::*;

#[test]
fn canonical_source_convert_render_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_convert_render",
    )
    .unwrap();
    let name = "test_source_convert_render";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    // The test compiles no copy of the draw: obs_source_video_render() of
    // the real libobs reaches the hidden symbol (Rust in hybrid, the
    // original C in the reference) in the graphics context. The render
    // needs the OpenGL core, so only Linux selects it.
    let selected = graph
        .select(&[("OS_LINUX".into(), true), ("HAVE_OBS_OPENGL".into(), true)].into())
        .unwrap();
    assert!(
        matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
        if path == "test/cmocka/test_source_convert_render.c")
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
        fs::read_to_string(root.join("libobs/build/ported-source-sets/source-convert-render.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-source-convert-render+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-convert-render+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-convert-render.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-convert-render.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-convert-render-fields.c.h\""));
    // obs-source.c.h keeps no copy of the draw.
    let source = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    for step in [
        "static void source_render(obs_source_t *source, gs_effect_t *effect)\n{",
        "obs_source_default_render_source_render(obs_source_t *source, gs_effect_t *effect)\n{",
    ] {
        assert!(!source.contains(step), "{step}");
    }
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-source-source_convert_render.txt"),
    )
    .unwrap();
    let steps = ["obs_source_default_render_source_render"];
    assert_eq!(
        hidden
            .lines()
            .filter(|line| !line.starts_with('#'))
            .collect::<Vec<_>>(),
        steps
    );
    // Hidden, not exported: it has no EXPORT.
    for entry in fs::read_dir(root.join("libobs/cmake/rust-exports.d")).unwrap() {
        let text = fs::read_to_string(entry.unwrap().path()).unwrap();
        for step in steps {
            assert!(!text.lines().any(|line| line == step), "{step}");
        }
    }
}
