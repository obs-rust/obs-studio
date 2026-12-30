use super::*;

#[test]
fn canonical_source_filter_walk_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-source-get-size+.h.c")).unwrap();
    assert!(group.contains("#include \"libobs/obs-source-filter-walk.c.h\""));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains("#include \"libobs/obs-source-filter-walk.c.h\""));
    assert!(hybrid.contains("#include \"libobs/obs-source-filter-walk-fields.c.h\""));
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-source-source_filter_walk.txt"),
    )
    .unwrap();
    assert_eq!(
        hidden
            .lines()
            .filter(|line| !line.starts_with('#'))
            .collect::<Vec<_>>(),
        [
            "obs_source_filter_left",
            "obs_source_filter_release",
            "obs_source_filter_walks_free"
        ]
    );
}
