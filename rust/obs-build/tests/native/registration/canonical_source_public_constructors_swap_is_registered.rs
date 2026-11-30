use super::*;

#[test]
fn canonical_source_public_constructors_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    // Tier 2 is every cmocka test that creates a source through the real
    // libobs (test_source_create_internal_state among them): no copy of the
    // C is compiled into a test, so hybrid runs the Rust constructors and
    // the reference the original C.
    let ported = fs::read_to_string(
        root.join("libobs/build/ported-source-sets/source-public-constructors.json"),
    )
    .unwrap();
    assert!(ported.contains("build/libobs.ported-source-public-constructors+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-public-constructors+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-source-public-constructors.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-public-constructors.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-public-constructors-fields.c.h\""));
    let original = fs::read_to_string(root.join("libobs/obs-source.c.h")).unwrap();
    assert!(!original.contains("obs_source_t *obs_source_create("));
    let lines = |path: &str| {
        fs::read_to_string(root.join(path))
            .unwrap()
            .lines()
            .filter(|line| !line.starts_with('#'))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        lines("libobs/cmake/rust-exports.d/obs-source-source_public_constructors.txt"),
        ["obs_source_create", "obs_source_create_private"]
    );
    assert_eq!(
        lines("libobs/cmake/rust-hidden.d/obs-source-source_public_constructors.txt"),
        [
            "obs_source_create_canvas",
            "obs_source_create_private_with_canvas",
            "obs_source_create_set_last_ver"
        ]
    );
}
