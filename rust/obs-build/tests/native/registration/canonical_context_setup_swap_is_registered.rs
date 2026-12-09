use super::*;

#[test]
fn canonical_context_setup_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/context-setup.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-context-setup+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-context-setup+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-context-setup.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-context-setup.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-context-setup-fields.c.h\""));
    let hidden =
        fs::read_to_string(root.join("libobs/cmake/rust-hidden.d/obs-core-context_setup.txt"))
            .unwrap();
    for name in [
        "obs_context_data_init",
        "obs_context_data_free",
        "obs_context_init_control",
    ] {
        assert!(hidden.lines().any(|line| line.trim() == name), "{name}");
    }
    let support =
        fs::read_to_string(root.join("test/cmocka/context-runtime-link-support.c")).unwrap();
    assert!(support.contains("#include \"libobs/obs-context-setup-fields.c.h\""));
    assert!(!support.contains("#include \"libobs/obs-context-setup.c.h\""));
}
