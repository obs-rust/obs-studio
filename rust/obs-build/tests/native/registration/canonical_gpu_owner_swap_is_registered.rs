use super::*;

#[test]
fn canonical_gpu_owner_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/gpu-owner.json")).unwrap();
    assert!(ported.contains("build/libobs.ported-gpu-owner+.h.c"));
    let group = fs::read_to_string(root.join("libobs/build/libobs.ported-gpu-owner+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-gpu-owner.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-gpu-owner.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-gpu-owner-fields.c.h\""));
    let hidden =
        fs::read_to_string(root.join("libobs/cmake/rust-hidden.d/obs-core-gpu_owner.txt")).unwrap();
    for name in ["gpu_memory_hook", "obs_gpu_owner_pop", "obs_gpu_owner_push"] {
        assert!(hidden.lines().any(|line| line.trim() == name));
    }
    let support =
        fs::read_to_string(root.join("test/cmocka/build/rust-static-support.json")).unwrap();
    assert!(support.contains("test/cmocka/gpu-owner-link-support.c"));
}
