use super::*;

/// `libobs/obs-encoder-set-group.c.h` is swapped for the Rust
/// `obs-encoder::set_group`: the C reference keeps the original in its ported
/// group, hybrid `libobs` compiles only the private field adapter, the shim is
/// exported, and the standalone Rust-static tests get the adapter from the
/// shared link support.
#[test]
fn canonical_encoder_set_group_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    const ORIGINAL: &str = "libobs/obs-encoder-set-group.c.h";
    const FIELDS: &str = "libobs/obs-encoder-set-group-fields.c.h";
    const SHIM: &str = "obs_encoder_set_group";
    const ADAPTERS: [&str; 11] = [
        "obs_encoder_set_group_valid",
        "obs_encoder_set_group_group_of",
        "obs_encoder_set_group_lock",
        "obs_encoder_set_group_started",
        "obs_encoder_set_group_erase",
        "obs_encoder_set_group_clear",
        "obs_encoder_set_group_release",
        "obs_encoder_set_group_get_ref",
        "obs_encoder_set_group_push_back",
        "obs_encoder_set_group_set",
        "obs_encoder_set_group_unlock",
    ];

    let ported =
        fs::read_to_string(root.join("libobs/build/ported-source-sets/encoder-set-group.json"))
            .unwrap();
    assert!(ported.contains("build/libobs.ported-encoder-set-group+.h.c"));
    let group =
        fs::read_to_string(root.join("libobs/build/libobs.ported-encoder-set-group+.h.c")).unwrap();
    assert!(group.contains(&format!("#include \"{ORIGINAL}\"")));

    let hybrid = fs::read_to_string(root.join("libobs/build/libobs.core-output+.h.c")).unwrap();
    assert!(!hybrid.contains(&format!("#include \"{ORIGINAL}\"")));
    assert!(hybrid.contains(&format!("#include \"{FIELDS}\"")));

    let exports =
        fs::read_to_string(root.join("libobs/cmake/rust-exports.d/obs-encoder-set_group.txt"))
            .unwrap();
    let names: Vec<_> = exports
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    assert_eq!(names, [SHIM]);

    let fields = fs::read_to_string(root.join(FIELDS)).unwrap();
    assert!(!fields.contains("EXPORT"));
    for name in ADAPTERS {
        assert!(fields.contains(name), "{name} missing from {FIELDS}");
    }

    let support = root.join("test/cmocka/encoder-set-group-link-support.c");
    let support_text = fs::read_to_string(&support).unwrap();
    assert!(support_text.contains(&format!("#include \"{FIELDS}\"")));
    let cmake =
        fs::read_to_string(root.join("test/cmocka/tests.d/encoder_set_group_link_support.cmake"))
            .unwrap();
    assert!(cmake.contains("libobs_rust-static"));
    assert!(cmake.contains("encoder-set-group-link-support.c"));

    let ffi = fs::read_to_string(root.join("rust/obs-encoder/src/ffi/set_group.rs")).unwrap();
    assert!(ffi.contains("#[unsafe(no_mangle)]"));
    assert!(ffi.contains("fn obs_encoder_set_group("));
    let main = fs::read_to_string(root.join("rust/obs-encoder/tests/encoder/main.rs")).unwrap();
    assert!(main.contains("mod set_group;"));
    assert!(main.contains("mod set_group_parity;"));

    let readme = fs::read_to_string(root.join("rust/README.md")).unwrap();
    assert!(
        readme.contains(ORIGINAL),
        "README row missing for {ORIGINAL}"
    );
    assert!(root.join("test/cmocka/test_encoder_set_group.c").exists());
}
