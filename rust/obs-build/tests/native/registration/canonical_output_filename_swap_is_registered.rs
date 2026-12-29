use super::*;
use obs_build::validation::graph::{Graph, Library, Source, Target};
use std::collections::BTreeSet;

/// The unchanged C test's target with the conditional C unit and the Rust
/// archive.
fn swapped_target<'a>(graph: &'a Graph, name: &str, c_unit: &str) -> &'a Target {
    let target = graph
        .targets
        .get(name)
        .unwrap_or_else(|| panic!("canonical graph omits {name}"));
    assert!(
        matches!(
            &target.sources[0],
            Source::Path(path) if path == &format!("test/cmocka/{name}.c")
        ),
        "{name}: the unchanged C test is the first source"
    );
    let Source::Conditional { path, requires } = &target.sources[1] else {
        panic!("{name}: the C unit must be the conditional source");
    };
    assert_eq!(path, c_unit);
    assert_eq!(
        format!("{requires:?}"),
        r#"Not { not: Fact("HAVE_LIBOBS_RUST_STATIC") }"#,
        "{name}: the C unit is compiled only without the Rust archive"
    );
    assert!(
        target.libraries.iter().any(|library| matches!(
            library,
            Library::Conditional { name, .. } if name == "libobs_rust-static"
        )),
        "{name}: hybrid libobs links the Rust shims"
    );
    assert!(
        target
            .includes
            .iter()
            .any(|directory| directory == "frontend/utility"),
        "{name}: the unchanged test includes frontend/utility"
    );
    assert_eq!(
        target
            .includes
            .iter()
            .any(|directory| directory == "plugins/obs-ffmpeg"),
        name.ends_with("reserve"),
        "{name}: the Linux mux case keeps its obs-ffmpeg include"
    );
    target
}

/// The frontend's swap: headers with its Rust, the C units without it, and
/// the crate linked into both staticlibs.
fn frontend_wiring(root: &Path) {
    let sets: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(root.join("frontend/build/source-sets.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        sets["OUTPUT_FILENAME_RUST_HEADER"]
            .as_array()
            .expect("OUTPUT_FILENAME_RUST_HEADER"),
        &[
            "utility/output-filename-format.h",
            "utility/output-filename-reserve.h"
        ]
    );
    let reference = sets["OUTPUT_FILENAME_REFERENCE"]
        .as_array()
        .expect("OUTPUT_FILENAME_REFERENCE");
    for group in [
        "build/frontend.utility-output-filename-format+.h.c",
        "build/frontend.utility-output-filename-reserve+.h.c",
    ] {
        assert!(
            reference.iter().any(|member| member == group),
            "the C reference keeps compiling {group}"
        );
        assert!(
            !sets["UI_UTILITY"]
                .as_array()
                .unwrap()
                .iter()
                .any(|member| member == group),
            "the frontend must not always compile {group}"
        );
    }

    let feature =
        fs::read_to_string(root.join("frontend/cmake/feature-output-filename.cmake")).unwrap();
    assert!(feature.contains("if(TARGET obs_frontend-static)"));
    assert!(feature.contains("obs_frontend_add_sources(OUTPUT_FILENAME_RUST_HEADER)"));
    assert!(feature.contains("obs_frontend_add_sources(OUTPUT_FILENAME_REFERENCE)"));

    let frontend = fs::read_to_string(root.join("rust/obs-frontend/src/lib.rs")).unwrap();
    assert!(frontend.contains("obs_output_filename_ffi::ffi as output_filename"));
    let libobs = fs::read_to_string(root.join("rust/libobs-rust/src/lib.rs")).unwrap();
    assert!(libobs.contains("obs_output_filename_ffi::ffi as output_filename_ffi"));
}

/// #6114: the two unchanged C tests compile `frontend/utility`'s C units only
/// without `libobs_rust-static` (the rollback/reference build) and link the
/// Rust shims through it in hybrid libobs; the frontend compiles the C units
/// only without its Rust, and the crate is wired into both staticlibs.
#[test]
fn canonical_output_filename_swap_is_registered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let graph = Graph::load_fragments(
        &root.join("test/cmocka/build/test-graph.d"),
        &[
            "test_output_filename_format",
            "test_output_filename_reserve",
        ],
    )
    .unwrap();
    swapped_target(
        &graph,
        "test_output_filename_format",
        "frontend/utility/output-filename-format.c.h",
    );
    swapped_target(
        &graph,
        "test_output_filename_reserve",
        "frontend/utility/output-filename-reserve.c.h",
    );
    frontend_wiring(&root);

    let hidden =
        fs::read_to_string(root.join("libobs/cmake/rust-hidden.d/obs-output-filename-mod.txt"))
            .unwrap();
    let listed: BTreeSet<&str> = hidden
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    assert_eq!(
        listed,
        BTreeSet::from([
            "output_filename_format",
            "output_filename_release",
            "output_filename_reservation_cancel",
            "output_filename_reservation_hand_over",
            "output_filename_reservation_hold",
            "output_filename_reserve",
        ])
    );
}
