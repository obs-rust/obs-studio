use super::*;

#[test]
fn canonical_sceneitem_group_add_remove_is_registered() {
    use obs_build::validation::graph::{ConditionalValue, Graph, Requirement, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_sceneitem_group_add_remove",
    )
    .unwrap();
    let name = "test_sceneitem_group_add_remove";
    let target = &graph.targets[name];
    assert!(matches!(target.sources.as_slice(), [Source::Path(path)]
        if path == "test/cmocka/test_sceneitem_group_add_remove.c"));
    assert_eq!(target.includes, ["libobs", "deps/libcaption"]);
    let [
        ConditionalValue::Name(core),
        ConditionalValue::Name(caption),
        ConditionalValue::Name(uthash),
        ConditionalValue::Name(cmocka),
        ConditionalValue::Conditional {
            name: pthreads,
            requires,
        },
        ConditionalValue::Name(simde),
    ] = target.libraries.as_slice()
    else {
        panic!("private scene header dependencies must be retained");
    };
    assert_eq!(
        [
            core.as_str(),
            caption.as_str(),
            uthash.as_str(),
            cmocka.as_str(),
            simde.as_str()
        ],
        [
            "OBS::libobs",
            "OBS::caption",
            "Uthash::Uthash",
            "OBS::native-test-cmocka",
            "SIMDe::SIMDe"
        ]
    );
    assert_eq!(pthreads, "OBS::w32-pthreads");
    assert!(matches!(requires, Requirement::Fact(fact) if fact == "OS_WINDOWS"));
    let test = &graph.tests[name];
    assert_eq!(test.target, name);
    assert_eq!(test.command, ["${target}"]);
    assert_eq!(test.suite, "core");
    assert_eq!(test.timeout_seconds, Some(30));
    assert_eq!(test.skip_return_code, Some(77));
    assert_eq!(test.optional_prefixes, [["xvfb-run", "-a"]]);
    assert!(
        matches!(&test.optional_prefixes_requires, Requirement::Fact(fact) if fact == "OS_LINUX")
    );
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let facts = ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"].map(|fact| (fact.into(), fact == os));
        let selected = graph.select(&facts.into()).unwrap();
        assert_eq!(selected.targets.len(), 1);
        assert!(selected.targets.contains_key(name));
        let test = &selected.tests[name];
        assert_eq!(test.optional_prefixes.is_empty(), os != "OS_LINUX");
    }
}
