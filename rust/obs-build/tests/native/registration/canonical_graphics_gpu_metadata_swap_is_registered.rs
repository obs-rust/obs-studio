use super::*;

#[test]
fn canonical_graphics_gpu_metadata_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_graphics_gpu_metadata",
    )
    .unwrap();
    let name = "test_graphics_gpu_metadata";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let selected = graph.select(&[(os.into(), true)].into()).unwrap();
        assert!(
            matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
            if path == "test/cmocka/test_graphics_gpu_metadata.c")
        );
        assert_eq!(selected.tests[name].target, name);
    }
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/graphics-gpu-metadata.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-graphics-gpu-metadata+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-graphics-gpu-metadata+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/graphics/graphics-gpu-metadata.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.graphics+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/graphics/graphics-gpu-metadata.c.h\""));
    assert!(hybrid.contains("#include \"libobs/graphics/graphics-gpu-metadata-fields.c.h\""));
    let exports =
        fs::read_to_string(root.join("libobs/cmake/rust-exports.d/obs-graphics-gpu_metadata.txt"))
            .unwrap();
    let symbols: Vec<_> = exports
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    assert_eq!(
        symbols,
        [
            "gs_get_driver_version",
            "gs_get_gpu_dmem",
            "gs_get_gpu_smem",
            "gs_get_renderer"
        ]
    );
}
