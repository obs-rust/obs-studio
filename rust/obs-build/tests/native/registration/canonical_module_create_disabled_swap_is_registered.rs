use super::*;

#[test]
fn canonical_module_create_disabled_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported = fs::read_to_string(
        root.join("libobs/build/ported-source-sets/module-create-disabled.json"),
    )
    .unwrap();
    assert!(ported.contains("build/libobs.ported-module-create-disabled+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-module-create-disabled+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-module-create-disabled.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-module-create-disabled.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-module-create-disabled-fields.c.h\""));
    let source = fs::read_to_string(root.join("libobs/obs-module.c.h")).unwrap();
    assert!(!source.contains("bool obs_create_disabled_module("));
    let exports = fs::read_to_string(
        root.join("libobs/cmake/rust-exports.d/obs-core-module_create_disabled.txt"),
    )
    .unwrap();
    assert_eq!(exports.trim(), "obs_create_disabled_module");
    let support =
        fs::read_to_string(root.join("test/cmocka/build/rust-static-support.json")).unwrap();
    assert!(support.contains("test/cmocka/module-create-disabled-link-support.c"));
}
