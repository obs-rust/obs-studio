use super::*;

#[test]
fn canonical_output_preferred_size_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_output_preferred_size",
    )
    .unwrap();
    let name = "test_output_preferred_size";
    let target = &graph.targets[name];
    assert_eq!(target.sources.len(), 1);
    assert!(
        matches!(&target.sources[0], Source::Path(path) if path == "test/cmocka/test_output_preferred_size.c")
    );
    assert_eq!(graph.tests[name].target, name);
    assert_eq!(graph.tests[name].command, ["${target}"]);
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let selected = graph
            .select(&[("OS_LINUX".into(), os == "OS_LINUX"), (os.into(), true)].into())
            .unwrap();
        assert_eq!(selected.targets.len(), 1);
        assert_eq!(selected.tests.len(), 1);
        assert!(selected.targets.contains_key(name));
        assert!(selected.tests.contains_key(name));
    }
    let extracted = root.join("libobs/obs-output-preferred-size.c.h");
    assert!(
        extracted.is_file(),
        "legacy wrapper must have its own C unit"
    );
    let include = "#include \"libobs/obs-output-preferred-size.c.h\"";
    let live = fs::read_to_string(root.join("libobs/build/libobs.core-output+.h.c")).unwrap();
    assert!(
        !live.contains(include),
        "hybrid libobs takes the Rust wrapper"
    );
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-output-preferred-size+.h.c"))
            .unwrap();
    assert!(
        group.contains(include),
        "the C reference keeps the original"
    );
    let original = fs::read_to_string(root.join("libobs/obs-output.c.h")).unwrap();
    assert!(!original.contains("void obs_output_set_preferred_size("));
    assert!(!original.contains("void obs_output_set_preferred_size2("));
    let indexed =
        fs::read_to_string(root.join("libobs/obs-output-set-preferred-size2.c.h")).unwrap();
    assert!(indexed.contains("void obs_output_set_preferred_size2("));
    // The indexed setter is Rust too (#6218): hybrid libobs keeps only its
    // adapter, and the C reference the original.
    let indexed_include = "#include \"libobs/obs-output-set-preferred-size2.c.h\"";
    assert!(!live.contains(indexed_include));
    assert!(live.contains("#include \"libobs/obs-output-set-preferred-size2-fields.c.h\""));
    let indexed_group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-output-set-preferred-size2+.h.c"))
            .unwrap();
    assert!(indexed_group.contains(indexed_include));
}
