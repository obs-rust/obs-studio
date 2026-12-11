use super::*;

#[test]
fn canonical_canvas_rename_source_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/canvas-rename-source.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-canvas-rename-source+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-canvas-rename-source+.h.c"))
            .unwrap();
    let original = "#include \"libobs/obs-canvas-rename-source.c.h\"";
    assert!(group.contains(original));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains(original));
    assert!(hybrid.contains("#include \"libobs/obs-canvas-rename-source-fields.c.h\""));
    let canvas = fs::read_to_string(root.join("libobs/obs-canvas.c.h")).unwrap();
    assert!(!canvas.contains("void obs_canvas_rename_source("));
    // Internal (obs-internal.h), so the shim is hidden, not exported.
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-core-canvas_rename_source.txt"),
    )
    .unwrap();
    let names: Vec<_> = hidden
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .collect();
    assert_eq!(names, ["obs_canvas_rename_source"]);
}
