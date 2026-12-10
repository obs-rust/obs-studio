use super::*;

#[test]
fn canonical_audio_monitoring_dedup_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported = fs::read_to_string(
        root.join("libobs/build/ported-source-sets/audio-monitoring-dedup.json"),
    )
    .unwrap();
    assert!(ported.contains("build/libobs.ported-audio-monitoring-dedup+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-audio-monitoring-dedup+.h.c"))
            .unwrap();
    assert!(group.contains("#include \"libobs/obs-audio-monitoring-dedup.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-audio-monitoring-dedup.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-audio-monitoring-dedup-fields.c.h\""));
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-core-audio_monitoring_dedup.txt"),
    )
    .unwrap();
    for name in [
        "apply_monitoring_deduplication",
        "set_monitoring_duplication_source",
    ] {
        assert!(hidden.lines().any(|line| line.trim() == name));
    }
    let support =
        fs::read_to_string(root.join("test/cmocka/build/rust-static-support.json")).unwrap();
    assert!(support.contains("test/cmocka/audio-monitoring-dedup-link-support.c"));
}
