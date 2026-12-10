use super::*;

#[test]
fn canonical_audio_init_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/audio-init.json")).unwrap();
    assert!(ported.contains("build/libobs.ported-audio-init+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-audio-init+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-audio-init.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-audio-init.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-audio-init-fields.c.h\""));
    let hidden =
        fs::read_to_string(root.join("libobs/cmake/rust-hidden.d/obs-core-audio_init.txt"))
            .unwrap();
    for name in ["obs_init_audio", "stop_audio", "obs_free_audio"] {
        assert!(hidden.lines().any(|line| line.trim() == name));
    }
    let support =
        fs::read_to_string(root.join("test/cmocka/build/rust-static-support.json")).unwrap();
    assert!(support.contains("test/cmocka/audio-init-link-support.c"));
}
