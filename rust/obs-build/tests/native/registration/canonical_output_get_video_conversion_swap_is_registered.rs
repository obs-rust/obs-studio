use super::*;

const ORIGINAL: &str = "libobs/obs-output-get-video-conversion.c.h";
const SUPPORT: &str = "libobs/obs-output-get-video-conversion-support.c.h";
const FIELDS: &str = "libobs/obs-output-get-video-conversion-fields.c.h";
const SHIM: &str = "obs_output_get_video_conversion";

/// The unchanged characterization keeps running the hybrid libobs; the swap
/// is wired through its own ported group, the core group's field adapter and
/// the export fragment, and the extracted original leaves `obs-output.c.h`.
#[test]
fn canonical_output_get_video_conversion_swap_is_registered() {
    use obs_build::validation::graph::{Graph, Source};
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut graph = Graph::load_fragment(
        &root.join("test/cmocka/build/test-graph.d"),
        "test_output_input_checks",
    )
    .unwrap();
    let name = "test_output_input_checks";
    let target = &graph.targets[name];
    assert_eq!(target.sources.len(), 1);
    assert!(
        matches!(&target.sources[0], Source::Path(path) if path == "test/cmocka/test_output_input_checks.c")
    );
    assert_eq!(graph.tests[name].target, name);
    assert_eq!(graph.tests[name].command, ["${target}"]);
    graph.targets.retain(|key, _| key == name);
    graph.tests.retain(|key, _| key == name);
    let selected = graph
        .select(&[("OS_LINUX".into(), true), ("HAVE_OBS_OPENGL".into(), true)].into())
        .unwrap();
    assert!(selected.targets.contains_key(name));
    assert!(selected.tests.contains_key(name));
    files_are_wired(&root);
}

/// The extracted original, the ported group, the hybrid group's adapter, the
/// export fragment, the standalone Rust-static link support and the oracle.
fn files_are_wired(root: &Path) {
    let original = format!("#include \"{ORIGINAL}\"");
    let ported = fs::read_to_string(
        root.join("libobs/build/ported-source-sets/output-video-conversion.json"),
    )
    .unwrap();
    assert!(ported.contains("build/libobs.ported-output-video-conversion+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-output-video-conversion+.h.c"))
            .unwrap();
    assert!(group.contains(&format!("#include \"{SUPPORT}\"")));
    assert!(group.contains(&original));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-output+.h.c")).unwrap();
    assert!(!hybrid.contains(&original));
    // The C-owned private view stays in the hybrid group for the Rust shim.
    let fields = format!("#include \"{FIELDS}\"");
    assert!(hybrid.contains(&fields));
    // The extracted original left the large file it came from.
    let large = fs::read_to_string(root.join("libobs/obs-output.c.h")).unwrap();
    assert!(!large.contains(&format!("const struct video_scale_info *{SHIM}(")));
    let fields_text = fs::read_to_string(root.join(FIELDS)).unwrap();
    for name in [
        "obs_output_get_video_conversion_log_encoded",
        "obs_output_get_video_conversion_log_video",
        "obs_output_get_video_conversion_set",
        "obs_output_get_video_conversion_width",
        "obs_output_get_video_conversion_height",
        "obs_output_get_video_conversion_scaled_width",
        "obs_output_get_video_conversion_scaled_height",
        "obs_output_get_video_conversion_video",
        "obs_output_get_video_conversion_write_set",
        "obs_output_get_video_conversion_write_scaled",
        "obs_output_get_video_conversion_address",
    ] {
        assert!(fields_text.contains(name), "{name} missing from {FIELDS}");
    }
    let support = fs::read_to_string(root.join(SUPPORT)).unwrap();
    for name in [
        "flag_encoded",
        "log_flag_encoded",
        "flag_video",
        "log_flag_video",
    ] {
        assert!(support.contains(name), "{name} missing from {SUPPORT}");
    }
    let exports = fs::read_to_string(
        root.join("libobs/cmake/rust-exports.d/obs-output-get_video_conversion.txt"),
    )
    .unwrap();
    let names: Vec<_> = exports
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .collect();
    assert_eq!(names, [SHIM]);
    let link = fs::read_to_string(root.join("test/cmocka/output-video-conversion-link-support.c"))
        .unwrap();
    assert!(link.contains(&fields));
    let fragment =
        fs::read_to_string(root.join("test/cmocka/consolidated-link-support.cmake")).unwrap();
    assert!(fragment.contains("libobs_rust-static"));
    assert!(fragment.contains("output-video-conversion-link-support.c"));
    let shim =
        fs::read_to_string(root.join("rust/obs-output/src/ffi/get_video_conversion.rs")).unwrap();
    assert!(shim.contains(SHIM));
    assert!(shim.contains("obs_output_get_video_conversion_write_scaled"));
    let oracle = fs::read_to_string(
        root.join("rust/obs-c-oracle/oracle.d/output-get-video-conversion.list"),
    )
    .unwrap();
    assert!(oracle.contains(ORIGINAL));
    let support_oracle = fs::read_to_string(
        root.join("rust/obs-c-oracle/oracle.d/output-get-video-conversion-support.list"),
    )
    .unwrap();
    assert!(support_oracle.contains(SUPPORT));
    let wrapper =
        fs::read_to_string(root.join("rust/obs-c-oracle/oracle/output_get_video_conversion.c"))
            .unwrap();
    assert!(wrapper.contains("output-get-video-conversion-fields.inc"));
    assert!(wrapper.contains("output-get-video-conversion.inc"));
}
