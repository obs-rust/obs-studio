use super::*;

const ORIGINAL: &str = "libobs/obs-output-enum-types-with-protocol.c.h";
const FIELDS: &str = "libobs/obs-output-enum-types-with-protocol-fields.c.h";
const SHIM: &str = "obs_enum_output_types_with_protocol";

/// The unchanged characterization keeps running the hybrid libobs; the swap
/// is wired through its own ported group, the core group's field adapter and
/// the export fragment.
#[test]
fn canonical_output_enum_types_with_protocol_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragments(
        &root.join("test/cmocka/build/test-graph.d"),
        &["test_output_protocol_null", "test_output_protocols"],
    )
    .unwrap();
    let name = "test_output_protocols";
    let target = &graph.targets[name];
    assert_eq!(target.sources.len(), 1);
    assert!(
        matches!(&target.sources[0], Source::Path(path) if path == "test/cmocka/test_output_protocols.c")
    );
    let null_target = &graph.targets["test_output_protocol_null"];
    assert_eq!(null_target.sources.len(), 1);
    assert!(matches!(
        &null_target.sources[0],
        Source::Path(path) if path == "test/cmocka/test_output_protocol_null.c"
    ));
    for name in [name, "test_output_protocol_null"] {
        assert_eq!(graph.tests[name].target, name);
        assert_eq!(graph.tests[name].command, ["${target}"]);
    }
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        let selected = graph
            .select(&[("OS_LINUX".into(), os == "OS_LINUX"), (os.into(), true)].into())
            .unwrap();
        assert!(selected.targets.contains_key(name));
        assert!(selected.tests.contains_key(name));
    }
    files_are_wired(&root);
}

/// The ported group, the hybrid group, the export fragment and the standalone
/// Rust-static link support.
fn files_are_wired(root: &Path) {
    let original = format!("#include \"{ORIGINAL}\"");
    let ported = fs::read_to_string(
        root.join("libobs/build/ported-source-sets/output-enum-types-with-protocol.json"),
    )
    .unwrap();
    assert!(ported.contains("build/libobs.ported-output-enum-types-with-protocol+.h.c"));
    let group = fs::read_to_string(
        root.join("libobs/build/libobs.ported-output-enum-types-with-protocol+.h.c"),
    )
    .unwrap();
    assert!(group.contains(&original));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-output+.h.c")).unwrap();
    assert!(!hybrid.contains(&original));
    // The C-owned core view stays in the hybrid group for the Rust shim.
    let fields = format!("#include \"{FIELDS}\"");
    assert!(hybrid.contains(&fields));
    let fields_text = fs::read_to_string(root.join(FIELDS)).unwrap();
    for name in [
        "obs_output_enum_types_with_protocol_count",
        "obs_output_enum_types_with_protocol_flags",
        "obs_output_enum_types_with_protocol_protocols",
        "obs_output_enum_types_with_protocol_id",
    ] {
        assert!(fields_text.contains(name), "{name} missing from {FIELDS}");
    }
    let exports = fs::read_to_string(
        root.join("libobs/cmake/rust-exports.d/obs-output-output_enum_types_with_protocol.txt"),
    )
    .unwrap();
    let names: Vec<_> = exports
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .collect();
    assert_eq!(names, [SHIM]);
    let link =
        fs::read_to_string(root.join("test/cmocka/output-enum-types-with-protocol-link-support.c"))
            .unwrap();
    assert!(link.contains(&fields));
    let fragment =
        fs::read_to_string(root.join("test/cmocka/consolidated-link-support.cmake")).unwrap();
    assert!(fragment.contains("libobs_rust-static"));
    assert!(fragment.contains("output-enum-types-with-protocol-link-support.c"));
    assert!(fragment.contains("core-texture-activity-link-stubs.c"));
    let shim =
        fs::read_to_string(root.join("rust/obs-output/src/ffi/output_enum_types_with_protocol.rs"))
            .unwrap();
    assert!(shim.contains(SHIM));
    assert!(shim.contains("obs_is_output_protocol_registered"));
}
