#[path = "../../oracle_incremental.rs"]
mod incremental;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

#[test]
fn write_if_changed_preserves_existing_file_when_identical_and_updates_on_change() {
    let dir = crate::common::ScratchDir::new("obs-oracle-inc-write");
    let target = dir.path().join("extract.inc");

    assert!(incremental::write_if_changed(&target, b"int x = 1;\n").unwrap());
    assert!(!incremental::write_if_changed(&target, b"int x = 1;\n").unwrap());
    assert!(incremental::write_if_changed(&target, b"int x = 2;\n").unwrap());
    assert_eq!(std::fs::read(&target).unwrap(), b"int x = 2;\n");
}

#[test]
fn parse_depfile_handles_continuations_escapes_and_windows_drives() {
    let base = Path::new("/repo/rust/obs-c-oracle");
    let unix_dep = "/out/07ea-dstr.o: \\\n \
        oracle/dstr.c \\\n \
        /repo/libobs/util/dstr.h \\\n \
        /path/with\\ spaces/my\\#header\\ $$1.h\n";
    let deps = incremental::parse_depfile(unix_dep, base).expect("valid unix depfile");
    assert_eq!(
        deps,
        vec![
            PathBuf::from("/repo/rust/obs-c-oracle/oracle/dstr.c"),
            PathBuf::from("/repo/libobs/util/dstr.h"),
            PathBuf::from("/path/with spaces/my#header $1.h"),
        ]
    );

    let win_dep = "C:/out/07ea-dstr.o: C:/repo/oracle/dstr.c \\\r\n \
        C:/Program\\ Files/sdk/inc.h\r\n";
    let win_deps = incremental::parse_depfile(win_dep, base).expect("valid windows depfile");
    assert_eq!(
        win_deps,
        vec![
            PathBuf::from("C:/repo/oracle/dstr.c"),
            PathBuf::from("C:/Program Files/sdk/inc.h"),
        ]
    );
}

#[test]
fn parse_depfile_rejects_missing_separator_or_empty_deps() {
    let base = Path::new("/repo");
    assert!(incremental::parse_depfile("", base).is_none());
    assert!(incremental::parse_depfile("target_without_colon", base).is_none());
    assert!(incremental::parse_depfile("/out/foo.o:   \n", base).is_none());
}

#[test]
fn whole_archive_freshness_checks_stamp_and_msvc_lib() {
    let dir = crate::common::ScratchDir::new("obs-oracle-inc-archive");
    let out = dir.path();

    assert!(!incremental::whole_archive_is_fresh(
        out,
        "jansson_vendor",
        "key-1",
        false
    ));
    std::fs::write(out.join("libjansson_vendor.a"), b"!<arch>\n").unwrap();
    incremental::write_archive_stamp(out, "jansson_vendor", "key-1").unwrap();

    assert!(incremental::whole_archive_is_fresh(
        out,
        "jansson_vendor",
        "key-1",
        false
    ));
    assert!(!incremental::whole_archive_is_fresh(
        out,
        "jansson_vendor",
        "key-2",
        false
    ));
    // MSVC requires the companion `<name>.lib` archive as well.
    assert!(!incremental::whole_archive_is_fresh(
        out,
        "jansson_vendor",
        "key-1",
        true
    ));
    std::fs::write(out.join("jansson_vendor.lib"), b"!<arch>\n").unwrap();
    assert!(incremental::whole_archive_is_fresh(
        out,
        "jansson_vendor",
        "key-1",
        true
    ));

    incremental::clear_archive_stamp(out, "jansson_vendor");
    assert!(!incremental::whole_archive_is_fresh(
        out,
        "jansson_vendor",
        "key-1",
        true
    ));
}

#[test]
fn tu_state_roundtrip_preserves_spaces_and_special_chars() {
    let mut entries = BTreeMap::new();
    entries.insert(
        PathBuf::from("/repo/oracle/with space.c"),
        incremental::TuEntry {
            obj_path: PathBuf::from("/out/dir with space/obj\\1.o"),
            deps: vec![
                (
                    PathBuf::from("/repo/libobs/util/dstr.h"),
                    "0123456789abcdef0123456789abcdef".to_string(),
                ),
                (
                    PathBuf::from("/repo/inc/tab\there.h"),
                    "fedcba9876543210fedcba9876543210".to_string(),
                ),
            ],
        },
    );
    let state = incremental::TuState {
        config_fingerprint: "cfg-abc".to_string(),
        archived_sources_hash: "srcs-xyz".to_string(),
        entries,
    };
    let text = incremental::serialize_tu_state(&state);
    let parsed = incremental::parse_tu_state(&text).expect("roundtrip parses");
    assert_eq!(parsed, state);
}

#[test]
fn incremental_plan_recompiles_only_affected_tu_and_tracks_add_delete_and_layout() {
    let dir = crate::common::ScratchDir::new("obs-oracle-inc-plan");
    let root = dir.path();
    let out = root.join("out");
    let inc = root.join("inc");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::create_dir_all(&inc).unwrap();

    let h_a = inc.join("a.h");
    let h_b = inc.join("b.h");
    let src_a = root.join("a.c");
    let src_b = root.join("b.c");
    let obj_a = out.join("a.o");
    let obj_b = out.join("b.o");
    std::fs::write(&h_a, b"#define A 1\n").unwrap();
    std::fs::write(&h_b, b"#define B 2\n").unwrap();
    std::fs::write(&src_a, b"#include \"a.h\"\n").unwrap();
    std::fs::write(&src_b, b"#include \"b.h\"\n").unwrap();
    std::fs::write(&obj_a, b"obj-a").unwrap();
    std::fs::write(&obj_b, b"obj-b").unwrap();
    std::fs::write(
        incremental::depfile_path_for_object(&obj_a),
        format!("{}: {} {}\n", obj_a.display(), src_a.display(), h_a.display()),
    )
    .unwrap();
    std::fs::write(
        incremental::depfile_path_for_object(&obj_b),
        format!("{}: {} {}\n", obj_b.display(), src_b.display(), h_b.display()),
    )
    .unwrap();
    std::fs::write(out.join("libobs_c_oracle.a"), b"!<arch>\n").unwrap();

    let sources = vec![src_a.clone(), src_b.clone()];
    let layout_before = incremental::hash_include_layout(&[inc.clone()]);
    let cfg = format!("cfg:{layout_before}");
    let mut cache = HashMap::new();
    let state = incremental::build_updated_tu_state(
        &sources,
        &cfg,
        None,
        &BTreeMap::new(),
        &[(src_a.clone(), obj_a.clone()), (src_b.clone(), obj_b.clone())],
        root,
        &mut cache,
    );

    // 1. Nothing changed: zero dirty TUs and existing archive is directly reusable.
    let mut cache = HashMap::new();
    let plan = incremental::plan_incremental_compile(
        &sources,
        &cfg,
        Some(&state),
        &out,
        "obs_c_oracle",
        false,
        &mut cache,
    );
    assert!(plan.dirty.is_empty());
    assert_eq!(plan.reusable.len(), 2);
    assert!(plan.archive_reuse_valid);

    // 2. Edit a.h: only a.c becomes dirty; b.c stays reusable.
    std::fs::write(&h_a, b"#define A 99\n").unwrap();
    let mut cache = HashMap::new();
    let plan = incremental::plan_incremental_compile(
        &sources,
        &cfg,
        Some(&state),
        &out,
        "obs_c_oracle",
        false,
        &mut cache,
    );
    assert_eq!(plan.dirty, vec![src_a.clone()]);
    assert_eq!(plan.reusable.get(&src_b), Some(&obj_b));
    assert!(!plan.archive_reuse_valid);

    // Restore a.h and test adding a new .c file: only c.c is dirty, layout unchanged.
    std::fs::write(&h_a, b"#define A 1\n").unwrap();
    let src_c = root.join("c.c");
    std::fs::write(&src_c, b"int c(void) { return 3; }\n").unwrap();
    assert_eq!(
        incremental::hash_include_layout(&[inc.clone()]),
        layout_before
    );
    let sources_added = vec![src_a.clone(), src_b.clone(), src_c.clone()];
    let mut cache = HashMap::new();
    let plan = incremental::plan_incremental_compile(
        &sources_added,
        &cfg,
        Some(&state),
        &out,
        "obs_c_oracle",
        false,
        &mut cache,
    );
    assert_eq!(plan.dirty, vec![src_c]);
    assert_eq!(plan.reusable.len(), 2);
    assert!(!plan.archive_reuse_valid);

    // 3. Delete b.c: 0 dirty compiles, but archive must be rebuilt to drop b.o.
    let sources_removed = vec![src_a.clone()];
    let mut cache = HashMap::new();
    let plan = incremental::plan_incremental_compile(
        &sources_removed,
        &cfg,
        Some(&state),
        &out,
        "obs_c_oracle",
        false,
        &mut cache,
    );
    assert!(plan.dirty.is_empty());
    assert_eq!(plan.reusable.len(), 1);
    assert!(!plan.archive_reuse_valid);

    // 4. Adding a header in an include directory changes include_layout -> full rebuild.
    std::fs::write(inc.join("shadow.h"), b"#define SHADOW 1\n").unwrap();
    let layout_after = incremental::hash_include_layout(&[inc.clone()]);
    assert_ne!(layout_after, layout_before);
    let cfg_after = format!("cfg:{layout_after}");
    let mut cache = HashMap::new();
    let plan = incremental::plan_incremental_compile(
        &sources,
        &cfg_after,
        Some(&state),
        &out,
        "obs_c_oracle",
        false,
        &mut cache,
    );
    assert_eq!(plan.dirty, sources);
    assert!(plan.reusable.is_empty());
}
