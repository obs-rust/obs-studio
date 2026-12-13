use super::*;

#[test]
fn canonical_source_load_entry_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/source-load-entry.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-source-load-entry+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-load-entry+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-source-load-entry.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-load-entry.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-load-entry-fields.c.h\""));
    // EXPORT in obs.h, so the shims are exported, not hidden.
    let exports =
        fs::read_to_string(root.join("libobs/cmake/rust-exports.d/obs-core-load_source.txt"))
            .unwrap();
    for name in ["obs_load_source", "obs_load_private_source"] {
        assert!(exports.lines().any(|line| line.trim() == name), "{name}");
    }
}
