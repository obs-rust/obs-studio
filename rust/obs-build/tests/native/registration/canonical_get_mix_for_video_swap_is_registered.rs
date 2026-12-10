use super::*;

#[test]
fn canonical_get_mix_for_video_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/get-mix-for-video.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-get-mix-for-video+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-get-mix-for-video+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-encoder-video-tex-active-mix.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-encoder-video-tex-active-mix.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-get-mix-for-video-fields.c.h\""));
    let hidden =
        fs::read_to_string(root.join("libobs/cmake/rust-hidden.d/obs-core-get_mix_for_video.txt"))
            .unwrap();
    assert!(
        hidden
            .lines()
            .any(|line| line.trim() == "get_mix_for_video")
    );
    let support =
        fs::read_to_string(root.join("test/cmocka/encoder-video-tex-active-mix-link-support.c"))
            .unwrap();
    assert!(support.contains("#include \"libobs/obs-get-mix-for-video-fields.c.h\""));
    assert!(!support.contains("#include \"libobs/obs-encoder-video-tex-active-mix.c.h\""));
}
