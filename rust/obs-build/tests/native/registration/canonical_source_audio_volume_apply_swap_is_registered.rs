use super::*;

#[test]
fn canonical_source_audio_volume_apply_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_audio_volume_apply",
    )
    .unwrap();
    let name = "test_source_audio_volume_apply";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    // The test compiles no copy of the step: the audio mix of the real
    // libobs reaches the hidden symbol (Rust in hybrid, the original C in
    // the reference). The mix needs the OpenGL core, so only Linux selects
    // it.
    let selected = graph
        .select(&[("OS_LINUX".into(), true), ("HAVE_OBS_OPENGL".into(), true)].into())
        .unwrap();
    assert!(
        matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
        if path == "test/cmocka/test_source_audio_volume_apply.c")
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
        root.join("libobs/build/ported-source-sets/source-audio-volume-apply.json"),
    )
    .unwrap();
    assert!(ported.contains("build/libobs.ported-source-audio-volume-apply+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-audio-volume-apply+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-audio-volume-apply.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-audio-volume-apply.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-audio-volume-apply-fields.c.h\""));
    // obs-source.c.h keeps no copy of the steps. The two callers' original
    // C moved to obs-source-audio-render-steps.c.h (#5923).
    let source = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    let callers =
        fs::read_to_string(root.join("libobs/obs-source-audio-render-steps.c.h")).unwrap();
    assert_eq!(
        callers
            .matches("obs_source_apply_audio_volume(source, mixers, channels, sample_rate);")
            .count(),
        2
    );
    for step in [
        "apply_audio_actions(obs_source_t *source",
        "apply_audio_action(obs_source_t *source",
        "multiply_output_audio(obs_source_t *source",
        "multiply_vol_data(obs_source_t *source",
    ] {
        assert!(!source.contains(step), "{step}");
    }
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-source-source_audio_volume_apply.txt"),
    )
    .unwrap();
    let step = "obs_source_apply_audio_volume";
    assert!(hidden.lines().any(|line| line == step));
    // Hidden, not exported: obs-internal.h declares it without EXPORT.
    for entry in fs::read_dir(root.join("libobs/cmake/rust-exports.d")).unwrap() {
        let text = fs::read_to_string(entry.unwrap().path()).unwrap();
        assert!(!text.lines().any(|line| line == step));
    }
}
