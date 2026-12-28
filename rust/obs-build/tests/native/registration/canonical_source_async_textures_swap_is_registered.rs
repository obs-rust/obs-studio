use super::*;

#[test]
fn canonical_source_async_textures_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_async_textures",
    )
    .unwrap();
    let name = "test_source_async_textures";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    // The test compiles no copy of the upload: the video thread of the real
    // libobs reaches the hidden symbols (Rust in hybrid, the original C in
    // the reference) when it renders the source. The render needs the
    // OpenGL core, so only Linux selects it.
    let selected = graph
        .select(&[("OS_LINUX".into(), true), ("HAVE_OBS_OPENGL".into(), true)].into())
        .unwrap();
    assert!(
        matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
        if path == "test/cmocka/test_source_async_textures.c")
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
        fs::read_to_string(root.join("libobs/build/ported-source-sets/source-async-textures.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-source-async-textures+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-async-textures+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-async-textures.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-async-textures.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-async-textures-fields.c.h\""));
    // get_convert_type() went with set_async_texture_size() (#5951), and
    // obs-source.c.h keeps no copy of the upload or its steps.
    let size = fs::read_to_string(root.join("libobs/obs-source-async-texture-size.c.h")).unwrap();
    assert!(size.contains("static inline enum convert_type get_convert_type("));
    let source = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    for step in [
        "bool update_async_textures(struct obs_source *source",
        "bool update_async_texture(struct obs_source *source",
        "update_async_texrender(struct obs_source *source",
        "upload_raw_frame(gs_texture_t",
        "select_conversion_technique(enum video_format",
        "need_linear_output(enum video_format",
        "set_eparam(gs_effect_t",
    ] {
        assert!(!source.contains(step), "{step}");
    }
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-source-source_async_textures.txt"),
    )
    .unwrap();
    for step in ["update_async_texture", "update_async_textures"] {
        assert!(hidden.lines().any(|line| line == step), "{step}");
        // Hidden, not exported: obs-internal.h declares them without EXPORT.
        for entry in fs::read_dir(root.join("libobs/cmake/rust-exports.d")).unwrap() {
            let text = fs::read_to_string(entry.unwrap().path()).unwrap();
            assert!(!text.lines().any(|line| line == step), "{step}");
        }
    }
}
