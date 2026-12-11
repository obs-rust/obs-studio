use super::*;

#[test]
fn canonical_canvas_source_list_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/canvas-source-list.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-canvas-source-list+.h.c"));
    let group = fs::read_to_string(root.join("libobs/build/libobs.ported-canvas-source-list+.h.c"))
        .unwrap();
    let original = "#include \"libobs/obs-canvas-source-list.c.h\"";
    assert!(group.contains(original));
    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-source+.h.c")).unwrap();
    assert!(!hybrid.contains(original));
    assert!(hybrid.contains("#include \"libobs/obs-canvas-source-list-fields.c.h\""));
    let canvas = fs::read_to_string(root.join("libobs/obs-canvas.c.h")).unwrap();
    assert!(!canvas.contains("void obs_canvas_insert_source("));
    assert!(!canvas.contains("void obs_canvas_remove_source("));
    // Internal (obs-internal.h), so the shims are hidden, not exported.
    let hidden =
        fs::read_to_string(root.join("libobs/cmake/rust-hidden.d/obs-core-canvas_source_list.txt"))
            .unwrap();
    let names: Vec<_> = hidden
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .collect();
    assert_eq!(
        names,
        ["obs_canvas_insert_source", "obs_canvas_remove_source"]
    );
}
