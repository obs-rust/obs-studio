use super::*;

#[test]
fn canonical_hotkey_background_state_swap_is_registered() {
    use obs_build::validation::graph::Graph;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let raw: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("test/cmocka/build/test-graph.json")).unwrap())
            .unwrap();
    let original = "libobs/obs-hotkey-background-state.c.h";
    let adapter = "test/cmocka/hotkey-background-state-link-support.c";
    let mut consumers = 0;
    for (name, target) in raw["targets"].as_object().unwrap() {
        let sources = target["sources"].as_array().unwrap();
        assert!(!sources.contains(&serde_json::json!(original)), "{name}");
        if sources.contains(&serde_json::json!("libobs/obs-hotkey.c.h")) {
            consumers += 1;
            assert!(sources.contains(&serde_json::json!(adapter)), "{name}");
            assert!(
                target["definitions"]
                    .as_array()
                    .unwrap()
                    .contains(&serde_json::json!(
                        "obs_hotkeys_get_background_state=obs_hotkeys_get_background_state_rust"
                    )),
                "{name}"
            );
        }
    }
    assert_eq!(consumers, 11);
    let mut graph = Graph::load(&root.join("test/cmocka/build/test-graph.json")).unwrap();
    graph
        .targets
        .retain(|name, _| name.starts_with("test_hotkey_background_state"));
    graph
        .tests
        .retain(|name, _| name.starts_with("test_hotkey_background_state"));
    for os in ["OS_LINUX", "OS_MACOS", "OS_WINDOWS"] {
        for rust in [false, true] {
            let selected = graph
                .select(&[(os.into(), true), ("HAVE_LIBOBS_RUST_STATIC".into(), rust)].into())
                .unwrap();
            assert!(
                selected
                    .targets
                    .contains_key("test_hotkey_background_state")
            );
            assert_eq!(
                selected
                    .targets
                    .contains_key("test_hotkey_background_state_rust"),
                rust
            );
            assert_eq!(
                selected
                    .tests
                    .contains_key("test_hotkey_background_state_rust"),
                rust
            );
        }
    }
    let core = fs::read_to_string(root.join("libobs/build/libobs.core+.h.c")).unwrap();
    assert!(!core.contains(&format!("\"{original}\"")));
    assert!(core.contains("obs-hotkey-background-state-fields.c.h"));
    let reference =
        fs::read_to_string(root.join("libobs/build/libobs.ported-hotkey-background-state+.h.c"))
            .unwrap();
    assert!(reference.contains(original));
}
