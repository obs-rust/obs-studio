use super::*;

#[test]
fn canonical_hotkeys_init_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/hotkeys-init.json")).unwrap();
    assert!(ported.contains("build/libobs.ported-hotkeys-init+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-hotkeys-init+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-core-hotkeys-init.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-core-hotkeys-init.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-core-hotkeys-init-fields.c.h\""));
    let hidden =
        fs::read_to_string(root.join("libobs/cmake/rust-hidden.d/obs-core-hotkeys_init.txt"))
            .unwrap();
    for name in ["obs_init_hotkeys", "stop_hotkeys", "obs_free_hotkeys"] {
        assert!(hidden.lines().any(|line| line.trim() == name));
    }
    // The adapters name the hotkey thread, the platform layer and the
    // registered-hotkey free, which standalone Rust-static fixtures don't
    // link, and none of them reaches the entries: no shared support member.
    let support =
        fs::read_to_string(root.join("test/cmocka/build/rust-static-support.json")).unwrap();
    assert!(!support.contains("hotkeys-init"));
}
