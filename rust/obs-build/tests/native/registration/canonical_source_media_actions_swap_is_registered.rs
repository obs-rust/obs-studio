use super::*;

#[test]
fn canonical_source_media_actions_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_media_actions",
    )
    .unwrap();
    let name = "test_source_media_actions";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    // Linux with OpenGL only: the drain is hidden, so the test reaches it
    // through the core's video thread, as test_source_video_tick_callbacks.
    let selected = graph
        .select(&[("OS_LINUX".into(), true), ("HAVE_OBS_OPENGL".into(), true)].into())
        .unwrap();
    // The test compiles no copy of the C: the real video tick of the real
    // libobs reaches it (Rust in hybrid, the original C in the reference).
    assert!(
        matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
        if path == "test/cmocka/test_source_media_actions.c")
    );
    assert_eq!(selected.tests[name].target, name);
    for (linux, opengl) in [(true, false), (false, true)] {
        let selected = graph
            .select(
                &[
                    ("OS_LINUX".into(), linux),
                    ("HAVE_OBS_OPENGL".into(), opengl),
                ]
                .into(),
            )
            .unwrap();
        assert!(!selected.targets.contains_key(name));
    }
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/source-media-actions.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-source-media-actions+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-media-actions+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-media-actions.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-media-actions.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-media-actions-fields.c.h\""));
    let source = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    assert!(!source.contains("void process_media_actions(obs_source_t *source)\n{"));
    // Hidden, not exported: obs-source.c.h declares it without EXPORT.
    let step = "process_media_actions";
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-source-source_media_actions.txt"),
    )
    .unwrap();
    assert_eq!(
        hidden
            .lines()
            .filter(|line| !line.starts_with('#'))
            .collect::<Vec<_>>(),
        [step]
    );
    for entry in fs::read_dir(root.join("libobs/cmake/rust-exports.d")).unwrap() {
        let text = fs::read_to_string(entry.unwrap().path()).unwrap();
        assert!(!text.lines().any(|line| line == step));
    }
}
