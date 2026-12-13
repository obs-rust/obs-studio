use super::*;

#[test]
fn canonical_raw_video_start_stop_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/raw-video-start-stop.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-raw-video-start-stop+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-raw-video-start-stop+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-raw-video-start-stop.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-raw-video-start-stop.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-raw-video-start-stop-fields.c.h\""));
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-core-raw_video_start_stop.txt"),
    )
    .unwrap();
    for name in ["start_raw_video", "stop_raw_video"] {
        assert!(hidden.lines().any(|line| line.trim() == name));
    }
    let support =
        fs::read_to_string(root.join("test/cmocka/build/rust-static-support.json")).unwrap();
    assert!(support.contains("test/cmocka/raw-video-start-stop-link-support.c"));
}
