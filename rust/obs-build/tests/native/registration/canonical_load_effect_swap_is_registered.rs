use super::*;

#[test]
fn canonical_load_effect_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/load-effect.json")).unwrap();
    assert!(ported.contains("build/libobs.ported-load-effect+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-load-effect+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-load-effect.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-load-effect.c.h\""));
    let hidden =
        fs::read_to_string(root.join("libobs/cmake/rust-hidden.d/obs-core-load_effect.txt"))
            .unwrap();
    assert!(hidden.lines().any(|line| line.trim() == "obs_load_effect"));
}
