use super::*;

#[test]
fn canonical_module_load_callback_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/module-load-callback.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-module-load-callback+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-module-load-callback+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-module-load-callback.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-module-load-callback.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-module-load-callback-fields.c.h\""));
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-core-module_load_callback.txt"),
    )
    .unwrap();
    assert!(
        hidden
            .lines()
            .any(|line| line.trim() == "load_all_callback")
    );
    let support =
        fs::read_to_string(root.join("test/cmocka/build/rust-static-support.json")).unwrap();
    assert!(support.contains("test/cmocka/module-load-callback-link-support.c"));
}
