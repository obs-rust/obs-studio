use super::*;

#[test]
fn canonical_module_open_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/module-open.json")).unwrap();
    assert!(ported.contains("build/libobs.ported-module-open+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-module-open+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-module-open.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-module-open.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-module-open-fields.c.h\""));
    let support =
        fs::read_to_string(root.join("test/cmocka/build/rust-static-support.json")).unwrap();
    assert!(support.contains("test/cmocka/module-open-link-support.c"));
}
