use super::*;

#[test]
fn canonical_context_list_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/context-list.json")).unwrap();
    assert!(ported.contains("build/libobs.ported-context-list+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-context-list+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-context-list.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-context-list.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-context-registry-fields.c.h\""));
    // The C reference walks its lists where the hybrid asks the registry (#7702).
    let reference = "#include \"libobs/obs-context-registry-reference.c.h\"";
    assert!(group.contains(reference));
    assert!(!hybrid.contains(reference));
    let hidden =
        fs::read_to_string(root.join("libobs/cmake/rust-hidden.d/obs-core-context_registry.txt"))
            .unwrap();
    for name in [
        "obs_context_data_insert",
        "obs_context_data_remove",
        "obs_context_wait",
        "obs_context_registry_first",
        "obs_context_registry_next",
        "obs_source_registry_walk",
    ] {
        assert!(hidden.lines().any(|line| line.trim() == name), "{name}");
    }
    let support =
        fs::read_to_string(root.join("test/cmocka/context-runtime-link-support.c")).unwrap();
    assert!(support.contains("#include \"libobs/obs-context-registry-fields.c.h\""));
    assert!(!support.contains("#include \"libobs/obs-context-list.c.h\""));
}
