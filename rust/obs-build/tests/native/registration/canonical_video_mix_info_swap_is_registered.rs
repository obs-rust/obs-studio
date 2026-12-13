use super::*;

#[test]
fn canonical_video_mix_info_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/video-mix-info.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-video-mix-info+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-video-mix-info+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-video-mix-info.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-video-mix-info.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-video-mix-info-fields.c.h\""));
    let hidden =
        fs::read_to_string(root.join("libobs/cmake/rust-hidden.d/obs-core-video_mix_info.txt"))
            .unwrap();
    for name in ["make_video_info", "set_video_matrix"] {
        assert!(hidden.lines().any(|line| line.trim() == name));
    }
    let support =
        fs::read_to_string(root.join("test/cmocka/build/rust-static-support.json")).unwrap();
    assert!(support.contains("test/cmocka/video-mix-info-link-support.c"));
}
