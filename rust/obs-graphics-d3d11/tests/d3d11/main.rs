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
mod boot_path;
mod device_lifecycle;
mod extras;
mod final_slice;
mod identity;
mod pure;
mod shaders;
mod surface;
mod swapchain;
mod textures;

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
    /// `deps/` (legacy layout), under `build/obs-graphics-d3d11/<hash>/out/`
    /// (Cargo 1.100+ `build-dir` layout), or in the profile directory
    /// `target/<triple>/debug/` when built directly. Check all three.
    pub(super) fn path() -> PathBuf {
        let exe_dir = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();
        for ancestor in exe_dir.ancestors().take(6) {
            let candidate = ancestor.join("libobs_d3d11.dll");
            if candidate.exists() {
                return candidate;
            }
            if ancestor.file_name().is_some_and(|name| name == "build") {
                let d3d11_dir = ancestor.join("obs-graphics-d3d11");
                if let Ok(entries) = std::fs::read_dir(&d3d11_dir) {
                    let newest = entries
                        .flatten()
                        .map(|entry| entry.path().join("out").join("libobs_d3d11.dll"))
                        .filter(|p| p.exists())
                        .max_by_key(|p| {
                            std::fs::metadata(p)
                                .and_then(|m| m.modified())
                                .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
                        });
                    if let Some(found) = newest {
                        return found;
                    }
                }
            }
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

    /// Loads the system module `name` (e.g. `dxgi.dll`), null when the host
    /// does not have it.
    pub(super) fn load_system(name: &str) -> *mut c_void {
        let wide = wide(name);
        // SAFETY: NUL-terminated wide string; the module stays loaded for
        // the lifetime of the process.
        unsafe { LoadLibraryW(wide.as_ptr()) }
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

/// Whether this host can create a DXGI factory, probed the way the backend
/// does it (`CreateDXGIFactory1` with `IID_IDXGIFactory1`). Real Windows
/// always can; Wine without a display or Vulkan driver (the CI's
/// `Rust Tests (windows, wine)` lane) cannot, and there the C backend's
/// `EnumD3DAdapters` throws "Failed to create DXGIFactory" and
/// `gs_device::InitFactory` throws `UnsupportedHWError`. The tests use this
/// probe to pin C's behaviour for both kinds of host instead of assuming a
/// factory exists. It loads `dxgi.dll` at run time rather than linking it,
/// so the test binary's imports stay what they were.
mod dxgi_probe {
    use std::ffi::c_void;

    /// `IID_IDXGIFactory1`: 770aae78-f26f-4dba-a829-253c83d1b387, in its
    /// `GUID` layout.
    #[repr(C)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }
    const IID_IDXGI_FACTORY1: Guid = Guid {
        data1: 0x770a_ae78,
        data2: 0xf26f,
        data3: 0x4dba,
        data4: [0xa8, 0x29, 0x25, 0x3c, 0x83, 0xd1, 0xb3, 0x87],
    };

    type CreateFactory1 = unsafe extern "system" fn(*const Guid, *mut *mut c_void) -> i32;

    /// `IUnknown::Release`, vtable slot 2.
    const SLOT_RELEASE: usize = 2;

    pub(super) fn factory_exists() -> bool {
        let module = super::dll::load_system("dxgi.dll");
        if module.is_null() {
            return false;
        }
        let proc = super::dll::addr(module, "CreateDXGIFactory1");
        if proc.is_null() {
            return false;
        }
        // SAFETY: `CreateDXGIFactory1` has this signature (dxgi.h), and a
        // function pointer and an object pointer have the same
        // representation on this target.
        let create: CreateFactory1 = unsafe { std::mem::transmute(proc) };
        let mut factory: *mut c_void = std::ptr::null_mut();
        // SAFETY: a valid IID and an out-pointer; on success we own one
        // reference to `factory`.
        let hr = unsafe { create(&IID_IDXGI_FACTORY1, &mut factory) };
        if hr < 0 || factory.is_null() {
            return false;
        }
        // SAFETY: `factory` is a live COM object we own one reference to;
        // slot 2 of every COM vtable is `IUnknown::Release`.
        unsafe {
            let vtable = *(factory as *const *const *const c_void);
            let release: unsafe extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(*vtable.add(SLOT_RELEASE));
            release(factory);
        }
        true
    }
}
