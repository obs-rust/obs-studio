use super::*;

#[test]
fn canonical_gpu_encode_start_stop_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/gpu-encode-start-stop.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-gpu-encode-start-stop+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-gpu-encode-start-stop+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-gpu-encode-start-stop.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-gpu-encode-start-stop.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-gpu-encode-start-stop-fields.c.h\""));
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-core-gpu_encode_start_stop.txt"),
    )
    .unwrap();
    for name in ["start_gpu_encode", "stop_gpu_encode"] {
        assert!(hidden.lines().any(|line| line.trim() == name));
    }
    let support =
        fs::read_to_string(root.join("test/cmocka/build/rust-static-support.json")).unwrap();
    assert!(support.contains("test/cmocka/gpu-encode-start-stop-link-support.c"));
}
