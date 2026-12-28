use super::*;

use obs_build::validation::graph::{ConditionalValue, Graph, Requirement, Source};

/// #6801: the window helpers keep one cmocka coverage target on Windows.
#[test]
fn canonical_window_helpers_list_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_window_helpers_list",
    )
    .unwrap();
    let name = "test_window_helpers_list";
    assert_target(&graph, name);
    assert_selection(&mut graph, name);
    files_are_wired(&root);
}

fn assert_target(graph: &Graph, name: &str) {
    let target = graph
        .targets
        .get(name)
        .expect("canonical graph omits window list coverage");
    assert!(matches!(target.sources.as_slice(), [Source::Path(path)]
        if path == "test/cmocka/test_window_helpers_list.c"));
    let libraries: Vec<_> = target
        .libraries
        .iter()
        .map(|library| match library {
            ConditionalValue::Name(name) => name.as_str(),
            _ => panic!("window list coverage must link libobs and cmocka"),
        })
        .collect();
    assert_eq!(libraries, ["OBS::libobs", "OBS::native-test-cmocka"]);
    assert!(matches!(
        &target.requires,
        Requirement::All { all }
            if matches!(all.as_slice(), [Requirement::Fact(fact)] if fact == "OS_WINDOWS")
    ));
    let test = graph
        .tests
        .get(name)
        .expect("canonical graph omits window list coverage");
    assert_eq!(test.target, name);
    assert_eq!(test.command, ["${target}"]);
    assert!(matches!(
        &test.requires,
        Requirement::All { all }
            if matches!(all.as_slice(), [Requirement::Fact(fact)] if fact == "OS_WINDOWS")
    ));
}

fn assert_selection(graph: &mut Graph, name: &str) {
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let facts = [
            ("OS_LINUX".into(), os == "OS_LINUX"),
            ("OS_MACOS".into(), os == "OS_MACOS"),
            ("OS_WINDOWS".into(), os == "OS_WINDOWS"),
        ]
        .into();
        let selected = graph.select(&facts).unwrap();
        assert_eq!(
            selected.targets.contains_key(name),
            os == "OS_WINDOWS",
            "{os}"
        );
        assert_eq!(
            selected.tests.contains_key(name),
            os == "OS_WINDOWS",
            "{os}"
        );
    }
}

fn files_are_wired(root: &Path) {
    let unit = root.join("libobs/util/windows/window-helpers.c.h");
    assert!(
        unit.is_file(),
        "the window helpers need their own translation unit"
    );
    let shared = fs::read_to_string(root.join("libobs/build/libobs.windows+.h.c")).unwrap();
    assert!(
        !shared.contains("util/windows/window-helpers.c.h"),
        "the unit left the shared Windows group"
    );
    // The original C builds only into the C reference.
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-window-helpers-windows+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/util/windows/window-helpers.c.h\""));
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/window-helpers.json"))
            .unwrap();
    assert!(ported.contains("\"build/libobs.ported-window-helpers-windows+.h.c\""));
    let hybrid =
        fs::read_to_string(root.join("libobs/build/libobs.rust-window-helpers-windows+.h.c"))
            .unwrap();
    let adapter = "#include \"libobs/util/windows/window-helpers-adapter.c.h\"";
    assert!(hybrid.contains(adapter));
    let rust: Vec<String> = serde_json::from_str(
        &fs::read_to_string(root.join("libobs/build/source-sets.d/LIBOBS_RUST_SOURCES.json"))
            .unwrap(),
    )
    .unwrap();
    let adapter_source = "build/libobs.rust-window-helpers-windows+.h.c";
    assert!(
        !rust.iter().any(|source| source == adapter_source),
        "the Windows adapter must not build on every host"
    );
    let windows: Vec<String> = serde_json::from_str(
        &fs::read_to_string(root.join("libobs/build/source-sets.d/LIBOBS_WINDOWS_SOURCES.json"))
            .unwrap(),
    )
    .unwrap();
    assert!(windows.iter().any(|source| source == adapter_source));
    assert!(
        !windows
            .iter()
            .any(|source| source == "build/libobs.ported-window-helpers-windows+.h.c"),
        "the C reference must not build on every Windows host"
    );
}
