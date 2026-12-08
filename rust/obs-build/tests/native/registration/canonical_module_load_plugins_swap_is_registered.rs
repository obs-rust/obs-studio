use super::*;

#[test]
fn canonical_module_load_plugins_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/module-load-plugins.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-module-load-plugins+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-module-load-plugins+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-module-load-plugins.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-module-load-plugins.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-module-load-plugins-fields.c.h\""));
    let source = fs::read_to_string(root.join("libobs/obs-module.c.h")).unwrap();
    assert!(!source.contains("void obs_load_plugins("));
    let exports = fs::read_to_string(
        root.join("libobs/cmake/rust-exports.d/obs-core-module_load_plugins.txt"),
    )
    .unwrap();
    assert_eq!(exports.trim(), "obs_load_plugins");
}
