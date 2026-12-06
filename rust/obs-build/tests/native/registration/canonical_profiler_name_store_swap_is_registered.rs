use super::*;

/// #6177: the accessor's C reference group, hybrid adapter and public export.
#[test]
fn canonical_profiler_name_store_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/profiler-name-store.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-profiler-name-store+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-profiler-name-store+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-context-profiler-name-store.c.h\""));
    // The hybrid group compiles only the field adapter: its Rust shim replaces
    // the accessor, so the original body must not also define the symbol.
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-context-profiler-name-store.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-context-profiler-name-store-fields.c.h\""));
    let exports = fs::read_to_string(
        root.join("libobs/cmake/rust-exports.d/obs-core-profiler_name_store.txt"),
    )
    .unwrap();
    assert_eq!(
        exports.lines().collect::<Vec<_>>(),
        ["obs_get_profiler_name_store"],
        "the accessor is public EXPORT, not hidden"
    );
    // The stale C link-support member for Rust-static consumers is gone: the
    // Rust archive supplies the accessor, and a second C definition of it in
    // the demand-linked support archive duplicates the symbol on the
    // mac-arm64 Tier 2 link (#6192 CI).
    let manifest =
        fs::read_to_string(root.join("test/cmocka/build/rust-static-support.json")).unwrap();
    assert!(!manifest.contains("profiler-name-store-link-support.c"));
    assert!(
        !root
            .join("test/cmocka/profiler-name-store-link-support.c")
            .exists()
    );
}
