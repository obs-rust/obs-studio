use super::*;

#[test]
fn canonical_source_filter_draw_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_source_process_filter_end",
    )
    .unwrap();
    // The existing test of the filter end draws both: it compiles no copy of
    // the C, so obs_source_process_filter_end() of the real libobs reaches the
    // hidden draws (Rust in hybrid, the original C in the reference).
    let name = "test_source_process_filter_end";
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    let selected = graph
        .select(&[("OS_LINUX".into(), true), ("HAVE_OBS_OPENGL".into(), true)].into())
        .unwrap();
    assert!(
        matches!(selected.targets[name].sources.as_slice(), [Source::Path(path)]
        if path == "test/cmocka/test_source_process_filter_end.c")
    );
    assert!(selected.targets[name].definitions.is_empty());
    assert_eq!(selected.tests[name].target, name);
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/source-filter-draw.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-source-filter-draw+.h.c"));
    let group = fs::read_to_string(root.join("libobs/build/libobs.ported-source-filter-draw+.h.c"))
        .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-filter-draw.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-filter-draw.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-filter-draw-fields.c.h\""));
    let source = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    assert!(!source.contains("render_filter_bypass("));
    assert!(!source.contains("render_filter_tex("));
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-source-source_filter_draw.txt"),
    )
    .unwrap();
    let steps = [
        "obs_source_process_filter_end_render_bypass",
        "obs_source_process_filter_end_render_tex",
    ];
    for step in steps {
        assert!(hidden.lines().any(|line| line == step), "{step}");
    }
    // Hidden, not exported: declared without EXPORT.
    for entry in fs::read_dir(root.join("libobs/cmake/rust-exports.d")).unwrap() {
        let text = fs::read_to_string(entry.unwrap().path()).unwrap();
        for step in steps {
            assert!(!text.lines().any(|line| line == step), "{step}");
        }
    }
}
