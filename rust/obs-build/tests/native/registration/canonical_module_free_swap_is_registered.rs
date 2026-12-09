use super::*;

#[test]
fn canonical_module_free_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/module-free.json")).unwrap();
    assert!(ported.contains("build/libobs.ported-module-free+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-module-free+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-module-free.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-module-free.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-module-free-fields.c.h\""));
    let hidden =
        fs::read_to_string(root.join("libobs/cmake/rust-hidden.d/obs-core-module_free.txt"))
            .unwrap();
    assert!(hidden.lines().any(|line| line.trim() == "free_module"));
    let support =
        fs::read_to_string(root.join("test/cmocka/build/rust-static-support.json")).unwrap();
    assert!(support.contains("test/cmocka/module-free-link-support.c"));
}
