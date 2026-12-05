use super::*;

#[test]
fn canonical_graphics_image_max_size_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let ported = fs::read_to_string(
        root.join("libobs/build/ported-source-sets/graphics-image-max-size.json"),
    )
    .unwrap();
    assert!(ported.contains("build/libobs.ported-graphics-image-max-size+.h.c"));
    let group = fs::read_to_string(
        root.join("libobs/build/libobs.ported-graphics-image-max-size+.h.c"),
    )
    .unwrap();
    assert!(group.contains("#include \"libobs/graphics/graphics-image-max-size.c.h\""));
    let sources =
        fs::read_to_string(root.join("libobs/build/source-sets.d/LIBOBS_SOURCES.json")).unwrap();
    assert!(!sources.contains("libobs.graphics-image-max-size"));
    let modules = fs::read_to_string(root.join("libobs/build/modules.d/graphics.json")).unwrap();
    assert!(!modules.contains("graphics-image-max-size"));
    let hidden = fs::read_to_string(
        root.join("libobs/cmake/rust-hidden.d/obs-graphics-image_max_size.txt"),
    )
    .unwrap();
    let symbols: Vec<_> = hidden
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    assert_eq!(
        symbols,
        [
            "gs_image_max_texture_size",
            "gs_image_set_max_texture_size"
        ]
    );
    let fragment = fs::read_to_string(
        root.join("test/cmocka/tests.d/test_image_max_texture_size.cmake"),
    )
    .unwrap();
    assert!(fragment.contains("libobs/build/libobs.ported-graphics-image-max-size+.h.c"));
    let support =
        fs::read_to_string(root.join("test/cmocka/build/rust-static-support.json")).unwrap();
    assert!(!support.contains("graphics-image-max-size-link-support.c"));
}
