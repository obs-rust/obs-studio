use super::*;

#[test]
fn canonical_module_register_service_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported = fs::read_to_string(
        root.join("libobs/build/ported-source-sets/module-register-service.json"),
    )
    .unwrap();
    assert!(ported.contains("build/libobs.ported-module-register-service+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-module-register-service+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-module-register-service.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-module-register-service.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-module-register-service-fields.c.h\""));
    let source = fs::read_to_string(root.join("libobs/obs-module.c.h")).unwrap();
    assert!(!source.contains("void obs_register_service_s("));
    let exports = fs::read_to_string(
        root.join("libobs/cmake/rust-exports.d/obs-core-module_register_service.txt"),
    )
    .unwrap();
    assert_eq!(exports.trim(), "obs_register_service_s");
    let support =
        fs::read_to_string(root.join("test/cmocka/build/rust-static-support.json")).unwrap();
    assert!(support.contains("test/cmocka/module-register-service-link-support.c"));
}
