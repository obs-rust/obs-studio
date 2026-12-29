use super::*;

#[test]
fn canonical_source_async_cache_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_async_cache",
    )
    .unwrap();
    let name = "test_source_async_cache";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let selected = graph.select(&[(os.into(), true)].into()).unwrap();
        // The test compiles no copy of the cache: it reaches the hidden
        // symbols through the exported obs_source_output_video() of the
        // real libobs (Rust in hybrid, the original C in the reference).
        assert!(
            matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
            if path == "test/cmocka/test_source_async_cache.c")
        );
        assert!(selected.targets[name].definitions.is_empty());
        assert_eq!(selected.tests[name].target, name);
    }
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/source-async-cache.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-source-async-cache+.h.c"));
    let group = fs::read_to_string(root.join("libobs/build/libobs.ported-source-async-cache+.h.c"))
        .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-async-cache.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-async-cache.c.h\""));
    // The owner of the async frames (#7690) has the one accessor file.
    assert!(hybrid.contains("#include \"libobs/obs-source-async-frames-fields.c.h\""));
    assert!(
        !root
            .join("libobs/obs-source-async-cache-fields.c.h")
            .exists()
    );
    // obs-source.c.h keeps no copy of the cache or its steps.
    let source = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    for step in [
        "\nstruct obs_source_frame *cache_video(",
        "\nvoid free_async_cache(",
        "clean_cache(obs_source_t *source)",
        "async_cache_key(const struct obs_source",
        "async_frame_key(const struct obs_source_frame",
    ] {
        assert!(!source.contains(step), "{step}");
    }
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-source-source_async_cache.txt"),
    )
    .unwrap();
    for step in ["cache_video", "free_async_cache"] {
        assert!(hidden.lines().any(|line| line == step), "{step}");
        // Hidden, not exported: obs-internal.h declares them without
        // EXPORT.
        for entry in fs::read_dir(root.join("libobs/cmake/rust-exports.d")).unwrap() {
            let text = fs::read_to_string(entry.unwrap().path()).unwrap();
            assert!(!text.lines().any(|line| line == step), "{step}");
        }
    }
}
