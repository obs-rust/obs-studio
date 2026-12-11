//! obs-graphics-d3d11 integration tests: the D3D11 backend export surface
//! (obs-rust/obs-studio#6531). They run in `obs-tests-graphics`, the
//! Graphics category's amalgamated binary (ci/test_binary_cap.py: one
//! executable per category), included by `rust/obs-graphics/tests/graphics.rs`.
//!
//! The tests load the built `libobs_d3d11.dll` the way `gs_create()` loads a
//! renderer module (LoadLibrary + GetProcAddress) instead of linking this
//! crate's rlib: eleven of the required exports (`gs_texture_destroy`,
//! `gs_shader_destroy`, `gs_shader_set_texture`, ...) are already defined by
//! `obs-graphics` itself and by the C oracle that `obs-tests-graphics` links,
//! and two strong definitions of one symbol in a single link are an error.
//! The DLL is the shipped artifact anyway.

mod adapters;
mod device_lifecycle;
mod identity;
mod surface;

/// Runs `body` in a child test process: a `todo!()` or panic inside an
/// `extern "C"` export aborts the process instead of failing one test, which
/// would hide every other case. `here` is the caller's `module_path!()`;
/// libtest strips the crate-root segment from test names, so the child's
/// `--exact` filter is that path without the first segment, and a regrouping
/// of the modules cannot make the selector match zero tests.
fn isolated(here: &str, test: &str, body: impl FnOnce()) {
    const CHILD: &str = "OBS_GRAPHICS_D3D11_TEST_CHILD";
    if std::env::var_os(CHILD).is_some_and(|v| v == test) {
        body();
        return;
    }
    let selector = format!("{}::{test}", here.split_once("::").unwrap().1);
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("--exact")
        .arg(&selector)
        .env(CHILD, test)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    // The child must have actually run the case: a selector that matches
    // zero tests exits successfully without running `body`.
    assert!(
        out.status.success() && stdout.contains("1 passed"),
        "{test} failed in its child ({selector}):\n{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The built backend module and the two imports the renderer-module loader
/// uses on it.
mod dll {
    use std::ffi::c_void;
    use std::path::PathBuf;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryW(name: *const u16) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const i8) -> *mut c_void;
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    /// The backend cdylib's path. Cargo keeps a dev-dependency's cdylib in
    /// `deps/`, beside the test executable; building the crate itself
    /// (`soldr cargo build -p obs-graphics-d3d11`) puts it in the profile
    /// directory one level up instead. Check both.
    pub(super) fn path() -> PathBuf {
        let exe_dir = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();
        let beside = exe_dir.join("libobs_d3d11.dll");
        if beside.exists() {
            return beside;
        }
        exe_dir.parent().unwrap().join("libobs_d3d11.dll")
    }

    /// Loads the backend module, as the renderer-module loader does.
    pub(super) fn load() -> *mut c_void {
        let path = path();
        assert!(
            path.exists(),
            "the built backend is missing: {} (build it: soldr cargo build -p obs-graphics-d3d11)",
            path.display()
        );
        let wide = wide(&path.to_string_lossy());
        // SAFETY: NUL-terminated wide string; the module stays loaded for
        // the lifetime of the process.
        let module = unsafe { LoadLibraryW(wide.as_ptr()) };
        assert!(
            !module.is_null(),
            "LoadLibraryW failed for {}",
            path.display()
        );
        module
    }

    /// The address of `name` in `module`, null when the module does not
    /// export it.
    pub(super) fn addr(module: *mut c_void, name: &str) -> *mut c_void {
        // `GetProcAddress` has no wide form; every export name here is
        // ASCII, and it must be NUL-terminated, which a Rust `str` is not.
        let name = std::ffi::CString::new(name).unwrap();
        // SAFETY: NUL-terminated string; the module stays loaded.
        unsafe { GetProcAddress(module, name.as_ptr().cast()) }
    }

    /// [`addr`], panicking when the export is missing.
    pub(super) fn require(module: *mut c_void, name: &str) -> *mut c_void {
        let proc = addr(module, name);
        assert!(!proc.is_null(), "the backend module does not export {name}");
        proc
    }
}
