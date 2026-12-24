//! The module's exports, against what the loader asks for and against what
//! the C module has. `load_graphics_imports()` fails the whole load with
//! "Could not load function '%s'" when one required export is missing.

use std::collections::BTreeSet;

use super::c_source::{
    Platform, c_module_exports, crate_exports, gs_exports_signatures, loader_imports,
};

/// The lists come out of a text parser, so check that it finds what is known
/// to be there. An empty list would make every other test here pass.
#[test]
fn the_loader_lists_are_complete() {
    for (platform, own) in [
        (Platform::Linux, "device_sync_wait"),
        (Platform::MacOs, "gs_texture_rebind_iosurface"),
        (Platform::Windows, "device_gdi_texture_available"),
    ] {
        let imports = loader_imports(platform);
        for name in ["device_get_name", "device_debug_marker_end", own] {
            assert!(imports.required.contains(name), "{platform:?}: {name}");
        }
        for name in ["gpu_get_renderer", "device_enum_adapters"] {
            assert!(imports.optional.contains(name), "{platform:?}: {name}");
        }
        for other in Platform::ALL.into_iter().filter(|&p| p != platform) {
            assert!(
                !loader_imports(other).required.contains(own),
                "{own} belongs to {platform:?}, not to {other:?}"
            );
        }
        // Every import is a field of `struct gs_exports`, and the reverse.
        let fields: BTreeSet<_> = gs_exports_signatures(platform).into_keys().collect();
        let all: BTreeSet<_> = &imports.required | &imports.optional;
        assert_eq!(all, fields, "{platform:?}");
    }
}

/// All three platforms, on every host, from the crate's source.
#[test]
fn the_crate_has_every_required_export_on_every_platform() {
    let mut missing = Vec::new();
    for platform in Platform::ALL {
        let exports = crate_exports(platform);
        for name in loader_imports(platform).required {
            if !exports.contains_key(&name) {
                missing.push((platform, name));
            }
        }
    }
    assert!(
        missing.is_empty(),
        "{} required exports are missing: {missing:?}",
        missing.len()
    );
}

#[test]
fn the_crate_exports_what_the_c_module_exports() {
    for platform in Platform::ALL {
        let exports: BTreeSet<_> = crate_exports(platform).into_keys().collect();
        assert_eq!(exports, c_module_exports(platform), "{platform:?}");
    }
}

/// A wrong parameter type would still load, and corrupt the call.
#[test]
fn the_signatures_match_struct_gs_exports() {
    for platform in Platform::ALL {
        let mut exports = crate_exports(platform);
        // In `device-exports.h` only: the loader does not ask for it.
        assert!(exports.remove("device_load_texture_srgb").is_some());
        let fields = gs_exports_signatures(platform);
        for (name, signature) in exports {
            assert_eq!(signature, fields[&name], "{platform:?}: {name}");
        }
    }
}

/// The same check on the module this host built, with the loader's own
/// method. This also covers the `#[cfg]`s that select the platform's file.
#[cfg(not(target_os = "macos"))]
#[test]
fn the_built_module_exports_what_the_c_module_exports() {
    let platform = if cfg!(windows) {
        Platform::Windows
    } else {
        Platform::Linux
    };
    let module = super::module::load();
    let resolves = |name: &String| {
        // SAFETY: only the address is looked up; nothing is called.
        unsafe { module.get::<unsafe extern "C" fn()>(name.as_bytes()) }.is_ok()
    };
    let imports = loader_imports(platform);
    let missing: Vec<_> = imports
        .required
        .iter()
        .filter(|name| !resolves(name))
        .collect();
    assert!(
        missing.is_empty(),
        "the module does not export {} required symbols: {missing:?}",
        missing.len()
    );
    let c_exports = c_module_exports(platform);
    for name in &imports.optional {
        assert_eq!(resolves(name), c_exports.contains(name), "{name}");
    }
}
