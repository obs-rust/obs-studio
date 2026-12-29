use super::*;

/// #3673: retain all 15 unchanged public context-name cases.
#[test]
fn canonical_context_names_is_registered() {
    use obs_build::validation::graph::{ConditionalValue, Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_context_names",
    )
    .unwrap();
    graph.retain_suite("core");
    let name = "test_context_names";
    let target = graph
        .targets
        .get(name)
        .expect("canonical graph omits context-name compatibility coverage");
    assert_eq!(target.sources.len(), 1);
    assert!(
        matches!(&target.sources[0], Source::Path(path) if path == "test/cmocka/test_context_names.c")
    );
    let libraries: Vec<_> = target
        .libraries
        .iter()
        .map(|library| match library {
            ConditionalValue::Name(name) => name.as_str(),
            _ => panic!("context-name libraries must be unconditional"),
        })
        .collect();
    assert_eq!(libraries, ["OBS::libobs", "OBS::native-test-cmocka"]);
    let test = &graph.tests[name];
    assert_eq!(test.target, name);
    assert_eq!(test.command, ["${target}"]);
    assert_eq!(test.timeout_seconds, None);
    assert_eq!(test.skip_return_code, None);
    assert_eq!(
        test.optional_prefixes,
        [["xvfb-run", "-a", "-s", "-screen 0 1280x1024x24 -noreset"]]
    );
    assert!(
        !root
            .join("test/cmocka/tests.d/test_context_names.cmake")
            .exists()
    );
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let selected = graph
            .select(&[("OS_LINUX".into(), os == "OS_LINUX"), (os.into(), true)].into())
            .unwrap();
        assert!(selected.targets.contains_key(name));
        assert!(selected.tests.contains_key(name));
        assert_eq!(
            selected.tests[name].optional_prefixes.is_empty(),
            os != "OS_LINUX"
        );
    }
}
