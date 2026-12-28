use super::*;

const ORIGINAL: &str = "libobs/obs-encoder-refcounts.c.h";
const FIELDS: &str = "libobs/obs-encoder-refcounts-fields.c.h";

/// The extracted group keeps the original for the C reference, the hybrid
/// group compiles neither it nor its old adapter, and the three shims are exported.
#[test]
fn canonical_encoder_refcounts_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/encoder-refcounts.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-encoder-refcounts+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-encoder-refcounts+.h.c")).unwrap();
    assert!(group.contains(&format!("#include \"{ORIGINAL}\"")));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-output+.h.c")).unwrap();
    assert!(!hybrid.contains(&format!("#include \"{ORIGINAL}\"")));
    // The shared control block (#7689) needs no adapter of this unit; only the
    // standalone test support below still compiles it.
    assert!(!hybrid.contains(&format!("#include \"{FIELDS}\"")));
    let live = fs::read_to_string(root.join("libobs/obs-encoder.c.h")).unwrap();
    assert!(!live.contains("void obs_encoder_release("));
    assert!(!live.contains("obs_encoder_t *obs_encoder_get_ref("));
    assert!(!live.contains("obs_encoder_t *obs_weak_encoder_get_encoder("));
    let exports =
        fs::read_to_string(root.join("libobs/cmake/rust-exports.d/obs-encoder-refcounts.txt"))
            .unwrap();
    let names: Vec<_> = exports
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .collect();
    assert_eq!(
        names,
        [
            "obs_encoder_release",
            "obs_encoder_get_ref",
            "obs_weak_encoder_get_encoder"
        ]
    );
    let support =
        fs::read_to_string(root.join("test/cmocka/encoder-refcounts-link-support.c")).unwrap();
    assert!(support.contains(&format!("#include \"{FIELDS}\"")));
    let fragment =
        fs::read_to_string(root.join("test/cmocka/consolidated-link-support.cmake")).unwrap();
    assert!(fragment.contains("libobs_rust-static"));
    assert!(fragment.contains("encoder-refcounts-link-support.c"));
}
