use super::*;

#[test]
fn canonical_context_setname_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/context-setname.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-context-setname+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-context-setname+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-context-setname.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-context-setname.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-context-setname-fields.c.h\""));
    let hidden =
        fs::read_to_string(root.join("libobs/cmake/rust-hidden.d/obs-core-context_setname.txt"))
            .unwrap();
    for name in ["obs_context_data_setname", "obs_context_data_setname_ht"] {
        assert!(hidden.lines().any(|line| line.trim() == name), "{name}");
    }
    let support =
        fs::read_to_string(root.join("test/cmocka/context-runtime-link-support.c")).unwrap();
    assert!(support.contains("#include \"libobs/obs-context-setname-fields.c.h\""));
    assert!(!support.contains("#include \"libobs/obs-context-setname.c.h\""));
}
