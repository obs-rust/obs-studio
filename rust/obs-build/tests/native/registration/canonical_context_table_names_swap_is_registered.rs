use super::*;

#[test]
fn canonical_context_table_names_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/context-table-names.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-context-table-names+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-context-table-names+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-context-table-names.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-context-table-names.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-context-table-names-fields.c.h\""));
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-core-context_table_names.txt"),
    )
    .unwrap();
    for name in [
        "obs_context_data_insert_name",
        "obs_context_data_remove_name",
    ] {
        assert!(hidden.lines().any(|line| line.trim() == name), "{name}");
    }
    let support =
        fs::read_to_string(root.join("test/cmocka/context-runtime-link-support.c")).unwrap();
    assert!(support.contains("#include \"libobs/obs-context-table-names-fields.c.h\""));
    assert!(!support.contains("#include \"libobs/obs-context-table-names.c.h\""));
}
