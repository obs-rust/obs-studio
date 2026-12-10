use super::*;

#[test]
fn canonical_data_init_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/data-init.json")).unwrap();
    assert!(ported.contains("build/libobs.ported-data-init+.h.c"));
    let group = fs::read_to_string(root.join("libobs/build/libobs.ported-data-init+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-core-data-init.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-core-data-init.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-core-data-init-fields.c.h\""));
    let hidden =
        fs::read_to_string(root.join("libobs/cmake/rust-hidden.d/obs-core-data_init.txt")).unwrap();
    assert!(hidden.lines().any(|line| line.trim() == "obs_init_data"));
    // The adapters name obs_data_create() and the core's private data, and
    // no standalone fixture reaches the entry: no shared support member.
    let support =
        fs::read_to_string(root.join("test/cmocka/build/rust-static-support.json")).unwrap();
    assert!(!support.contains("data-init"));
}
