use super::*;

const ORIGINAL: &str = "libobs/obs-output-strong-ref.c.h";
const FIELDS: &str = "libobs/obs-output-strong-ref-fields.c.h";

/// The ported group keeps the original for the C reference, the hybrid group
/// compiles neither it nor its old adapter, and the two shims are exported (#6216).
#[test]
fn canonical_output_strong_ref_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/output-strong-ref.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-output-strong-ref+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-output-strong-ref+.h.c")).unwrap();
    assert!(group.contains(&format!("#include \"{ORIGINAL}\"")));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-output+.h.c")).unwrap();
    assert!(!hybrid.contains(&format!("#include \"{ORIGINAL}\"")));
    // The shared control block (#7689) needs no adapter of this unit; only the
    // standalone test support below still compiles it.
    assert!(!hybrid.contains(&format!("#include \"{FIELDS}\"")));
    let exports = fs::read_to_string(
        root.join("libobs/cmake/rust-exports.d/obs-output-output_strong_ref.txt"),
    )
    .unwrap();
    let names: Vec<_> = exports
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .collect();
    assert_eq!(names, ["obs_output_get_ref", "obs_output_release"]);
    let support =
        fs::read_to_string(root.join("test/cmocka/output-strong-ref-link-support.c")).unwrap();
    assert!(support.contains(&format!("#include \"{FIELDS}\"")));
    let fragment =
        fs::read_to_string(root.join("test/cmocka/consolidated-link-support.cmake")).unwrap();
    assert!(fragment.contains("libobs_rust-static"));
    assert!(fragment.contains("output-strong-ref-link-support.c"));
}
