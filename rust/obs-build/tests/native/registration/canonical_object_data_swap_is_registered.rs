use super::*;

#[test]
fn canonical_object_data_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/object-data.json")).unwrap();
    assert!(ported.contains("build/libobs.ported-object-data+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-object-data+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-object-data.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-object-data.c.h\""));
    let exports =
        fs::read_to_string(root.join("libobs/cmake/rust-exports.d/obs-core-object_data.txt"))
            .unwrap();
    assert!(
        exports
            .lines()
            .any(|line| line.trim() == "obs_obj_get_data")
    );
    let support =
        fs::read_to_string(root.join("test/cmocka/context-runtime-link-support.c")).unwrap();
    assert!(!support.contains("#include \"libobs/obs-object-data.c.h\""));
}
