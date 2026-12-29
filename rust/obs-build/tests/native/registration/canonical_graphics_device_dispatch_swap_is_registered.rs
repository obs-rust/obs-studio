use super::*;

#[test]
fn canonical_graphics_device_dispatch_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_graphics_device_dispatch",
    )
    .unwrap();
    let name = "test_graphics_device_dispatch";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let selected = graph.select(&[(os.into(), true)].into()).unwrap();
        assert!(
            matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
            if path == "test/cmocka/test_graphics_device_dispatch.c")
        );
        assert_eq!(selected.tests[name].target, name);
    }
    let ported = fs::read_to_string(
        root.join("libobs/build/ported-source-sets/graphics-device-dispatch.json"),
    )
    .unwrap();
    assert!(ported.contains("build/libobs.ported-graphics-device-dispatch+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-graphics-device-dispatch+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/graphics/graphics-device-dispatch.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.graphics+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/graphics/graphics-device-dispatch.c.h\""));
    assert!(hybrid.contains("#include \"libobs/graphics/graphics-device-dispatch-fields.c.h\""));
    let exports = fs::read_to_string(
        root.join("libobs/cmake/rust-exports.d/obs-graphics-device_dispatch.txt"),
    )
    .unwrap();
    let symbols: Vec<_> = exports
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    assert_eq!(
        symbols,
        [
            "gs_debug_marker_begin",
            "gs_debug_marker_end",
            "gs_enable_framebuffer_srgb",
            "gs_enum_adapters",
            "gs_framebuffer_srgb_enabled",
            "gs_get_color_space",
            "gs_get_effect",
            "gs_get_render_target",
            "gs_get_zstencil_target",
            "gs_is_monitor_hdr",
            "gs_set_render_target_with_color_space",
            "gs_stage_texture"
        ]
    );
    let support =
        fs::read_to_string(root.join("test/cmocka/build/rust-static-support.json")).unwrap();
    assert!(support.contains("test/cmocka/graphics-device-dispatch-link-support.c"));
}
