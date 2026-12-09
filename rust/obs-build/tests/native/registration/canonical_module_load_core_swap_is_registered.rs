use super::*;

#[test]
fn canonical_module_load_core_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/module-load-core.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-module-load-core+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-module-load-core+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-module-load-core.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-module-load-core.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-module-load-core-fields.c.h\""));
    let exports =
        fs::read_to_string(root.join("libobs/cmake/rust-exports.d/obs-core-module_load_core.txt"))
            .unwrap();
    assert_eq!(exports.trim(), "obs_load_core_modules");
    let hidden =
        fs::read_to_string(root.join("libobs/cmake/rust-hidden.d/obs-core-module_load_core.txt"))
            .unwrap();
    assert!(hidden.lines().any(|line| line.trim() == "find_core_module"));
    let support =
        fs::read_to_string(root.join("test/cmocka/build/rust-static-support.json")).unwrap();
    assert!(support.contains("test/cmocka/module-load-core-link-support.c"));
}
