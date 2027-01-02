use super::*;

#[test]
fn canonical_scene_reorder_items_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_scene_reorder_items",
    )
    .unwrap();
    let name = "test_scene_reorder_items";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let selected = graph.select(&[(os.into(), true)].into()).unwrap();
        // The unchanged characterization compiles no copy of the reorder:
        // it calls the exported symbol of the real libobs (Rust in hybrid,
        // the original C in the reference).
        assert!(
            matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
            if path == "test/cmocka/test_scene_reorder_items.c")
        );
        assert_eq!(selected.tests[name].target, name);
    }
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/scene-reorder-items.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-scene-reorder-items+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-scene-reorder-items+.h.c"))
            .unwrap();
    // The reference reaches obs-scene.c.h's static helpers through the live
    // adapters, defined before the original that calls them.
    let support = group
        .find("#include \"libobs/obs-scene-reorder-items-support.c.h\"")
        .unwrap();
    let original = group
        .find("#include \"libobs/obs-scene-reorder-items.c.h\"")
        .unwrap();
    assert!(support < original);
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-scene-reorder-items.c.h\""));
    assert!(!hybrid.contains("#include \"libobs/obs-scene-reorder-items-support.c.h\""));
    // The C-owned seams stay in the production group, beside the helpers.
    assert!(hybrid.contains("#include \"libobs/obs-scene-reorder-items-fields.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-scene.c.h\""));
    let exports = fs::read_to_string(
        root.join("libobs/cmake/rust-exports.d/obs-scene-scene_reorder_items.txt"),
    )
    .unwrap();
    assert_eq!(
        exports.lines().collect::<Vec<_>>(),
        ["obs_scene_reorder_items"]
    );
}
