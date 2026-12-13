use super::*;

#[test]
fn canonical_source_save_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/source-save.json")).unwrap();
    assert!(ported.contains("build/libobs.ported-source-save+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-save+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-source-save-entry.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-save-entry.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-save-fields.c.h\""));
    // EXPORT in obs.h, so the shim is exported, not hidden.
    let exports =
        fs::read_to_string(root.join("libobs/cmake/rust-exports.d/obs-core-source_save.txt"))
            .unwrap();
    assert!(exports.lines().any(|line| line.trim() == "obs_save_source"));
}
