//! The D3D11 swap-chain, render-target and frame-lifecycle exports:
//! `device_swapchain_create`, `device_resize`, `device_get_color_space`,
//! `device_update_color_space`, `device_get_size`, `device_get_width`,
//! `device_get_height`, `device_zstencil_create`, `gs_zstencil_destroy`,
//! `device_set_render_target`, `device_set_render_target_with_color_space`,
//! `device_get_render_target`, `device_get_zstencil_target`,
//! `device_enable_framebuffer_srgb`, `device_framebuffer_srgb_enabled`,
//! `device_begin_frame`, `device_begin_scene`, `device_end_scene`,
//! `device_load_swapchain`, `device_clear`, `device_is_present_ready`,
//! `device_present`, `device_flush`, `gs_swapchain_destroy` and
//! `device_is_monitor_hdr` (`libobs-d3d11/d3d11-subsystem.cpp.hpp`,
//! `libobs-d3d11/d3d11-zstencilbuffer.cpp.hpp`).
//!
//! Each test runs in a child process (`super::isolated`) because against a
//! `todo!()` stub an `extern "C"` export aborts the process rather than
//! failing the test, which would hide every other case. The NULL-handle
//! cases run everywhere. The device-dependent bodies call `device_create`
//! first and skip when it fails (CI's Wine lane has no DXGI factory or D3D11
//! device), like `boot_path.rs` and `device_lifecycle.rs`.

use std::ffi::{c_int, c_void};

use super::{dll, dxgi_probe, isolated};

/// `GS_SUCCESS` / `GS_ERROR_NOT_SUPPORTED` (`libobs/graphics/graphics.h:475-478`).
const GS_SUCCESS: c_int = 0;
const GS_ERROR_NOT_SUPPORTED: c_int = -3;

/// `gs_color_format` (`libobs/graphics/graphics.h:56-80`).
const GS_BGRA: c_int = 5;
/// `gs_color_space` (`libobs/graphics/graphics.h:82-87`).
const GS_CS_SRGB: c_int = 0;
const GS_CS_SRGB_16F: c_int = 1;
const GS_CS_709_EXTENDED: c_int = 2;
const GS_CS_709_SCRGB: c_int = 3;
/// `gs_zstencil_format` (`libobs/graphics/graphics.h:89-95`).
const GS_ZS_NONE: c_int = 0;
const GS_Z24_S8: c_int = 2;
/// `GS_CLEAR_*` (`libobs/graphics/graphics.h:687-689`).
const GS_CLEAR_COLOR: u32 = 1;
const GS_CLEAR_DEPTH: u32 = 2;
const GS_CLEAR_STENCIL: u32 = 4;

/// `struct gs_window` (`libobs/graphics/graphics.h:480-490`).
#[repr(C)]
struct GsWindow {
    hwnd: *mut c_void,
}

/// `struct gs_init_data` (`libobs/graphics/graphics.h:492-499`).
#[repr(C)]
struct GsInitData {
    window: GsWindow,
    cx: u32,
    cy: u32,
    num_backbuffers: u32,
    format: c_int,
    zsformat: c_int,
    adapter: u32,
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<GsInitData>() == 32);

/// `struct vec4` (`libobs/graphics/vec4.h:32-40`): four floats.
#[repr(C)]
struct Vec4 {
    x: f32,
    y: f32,
    z: f32,
    w: f32,
}

const _: () = assert!(std::mem::size_of::<Vec4>() == 16);

/// The scoped exports of `struct gs_exports` (`libobs/graphics/graphics-internal.h`).
struct Exports {
    create: unsafe extern "C" fn(*mut *mut c_void, u32) -> c_int,
    destroy: unsafe extern "C" fn(*mut c_void),
    swapchain_create: unsafe extern "C" fn(*mut c_void, *const GsInitData) -> *mut c_void,
    resize: unsafe extern "C" fn(*mut c_void, u32, u32),
    get_color_space: unsafe extern "C" fn(*mut c_void) -> c_int,
    update_color_space: unsafe extern "C" fn(*mut c_void),
    get_size: unsafe extern "C" fn(*const c_void, *mut u32, *mut u32),
    get_width: unsafe extern "C" fn(*const c_void) -> u32,
    get_height: unsafe extern "C" fn(*const c_void) -> u32,
    zstencil_create: unsafe extern "C" fn(*mut c_void, u32, u32, c_int) -> *mut c_void,
    zstencil_destroy: unsafe extern "C" fn(*mut c_void),
    set_render_target: unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void),
    set_render_target_with_color_space:
        unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void, c_int),
    get_render_target: unsafe extern "C" fn(*const c_void) -> *mut c_void,
    get_zstencil_target: unsafe extern "C" fn(*const c_void) -> *mut c_void,
    enable_framebuffer_srgb: unsafe extern "C" fn(*mut c_void, bool),
    framebuffer_srgb_enabled: unsafe extern "C" fn(*mut c_void) -> bool,
    begin_frame: unsafe extern "C" fn(*mut c_void),
    begin_scene: unsafe extern "C" fn(*mut c_void),
    end_scene: unsafe extern "C" fn(*mut c_void),
    load_swapchain: unsafe extern "C" fn(*mut c_void, *mut c_void),
    clear: unsafe extern "C" fn(*mut c_void, u32, *const Vec4, f32, u8),
    is_present_ready: unsafe extern "C" fn(*mut c_void) -> bool,
    present: unsafe extern "C" fn(*mut c_void),
    flush: unsafe extern "C" fn(*mut c_void),
    swapchain_destroy: unsafe extern "C" fn(*mut c_void),
    is_monitor_hdr: unsafe extern "C" fn(*mut c_void, *mut c_void) -> bool,
}

impl Exports {
    fn load(module: *mut c_void) -> Self {
        Self {
            create: resolve(module, "device_create"),
            destroy: resolve(module, "device_destroy"),
            swapchain_create: resolve(module, "device_swapchain_create"),
            resize: resolve(module, "device_resize"),
            get_color_space: resolve(module, "device_get_color_space"),
            update_color_space: resolve(module, "device_update_color_space"),
            get_size: resolve(module, "device_get_size"),
            get_width: resolve(module, "device_get_width"),
            get_height: resolve(module, "device_get_height"),
            zstencil_create: resolve(module, "device_zstencil_create"),
            zstencil_destroy: resolve(module, "gs_zstencil_destroy"),
            set_render_target: resolve(module, "device_set_render_target"),
            set_render_target_with_color_space: resolve(
                module,
                "device_set_render_target_with_color_space",
            ),
            get_render_target: resolve(module, "device_get_render_target"),
            get_zstencil_target: resolve(module, "device_get_zstencil_target"),
            enable_framebuffer_srgb: resolve(module, "device_enable_framebuffer_srgb"),
            framebuffer_srgb_enabled: resolve(module, "device_framebuffer_srgb_enabled"),
            begin_frame: resolve(module, "device_begin_frame"),
            begin_scene: resolve(module, "device_begin_scene"),
            end_scene: resolve(module, "device_end_scene"),
            load_swapchain: resolve(module, "device_load_swapchain"),
            clear: resolve(module, "device_clear"),
            is_present_ready: resolve(module, "device_is_present_ready"),
            present: resolve(module, "device_present"),
            flush: resolve(module, "device_flush"),
            swapchain_destroy: resolve(module, "gs_swapchain_destroy"),
            is_monitor_hdr: resolve(module, "device_is_monitor_hdr"),
        }
    }
}

/// Resolves the export `name` of `module` as the function type `F` its field
/// pins (`libobs/graphics/graphics-internal.h`).
fn resolve<F: Copy>(module: *mut c_void, name: &str) -> F {
    let ptr = dll::require(module, name);
    assert_eq!(
        std::mem::size_of::<F>(),
        std::mem::size_of_val(&ptr),
        "{name}: a function pointer and an object pointer must have the same size"
    );
    // SAFETY: `ptr` is the loaded export, whose signature is `F` per the
    // caller's field type, and the sizes match (asserted).
    unsafe { std::mem::transmute_copy(&ptr) }
}

/// libobs's live allocation count (`bnum_allocs`), for leak assertions.
fn live_allocs() -> std::ffi::c_long {
    // SAFETY: always safe to call.
    unsafe { obs_util::ffi::bmem::bnum_allocs() }
}

/// Creates the D3D11 device the way `gs_create` does (adapter 0). On a host
/// without a usable DXGI factory or D3D11 device (CI's Wine lane)
/// `device_create` fails with C's documented `GS_ERROR_NOT_SUPPORTED` and a
/// NULL handle; the device-dependent bodies then skip.
fn create_device(exports: &Exports) -> Option<*mut c_void> {
    let mut device: *mut c_void = std::ptr::null_mut();
    // SAFETY: `device` is a valid out-param; `create` writes the handle there.
    let code = unsafe { (exports.create)(&mut device, 0) };
    if !dxgi_probe::factory_exists() {
        // C: InitFactory throws UnsupportedHWError before any adapter is touched.
        assert_eq!(
            code, GS_ERROR_NOT_SUPPORTED,
            "with no DXGI factory C's device_create reports GS_ERROR_NOT_SUPPORTED"
        );
    }
    if code == GS_SUCCESS {
        assert!(!device.is_null(), "GS_SUCCESS but p_device is NULL");
        Some(device)
    } else {
        assert!(device.is_null(), "error {code} but p_device is non-NULL");
        eprintln!("skipping device-dependent swap-chain assertions: device_create returned {code}");
        None
    }
}

/// A recognisable, never-dereferenced token standing in for a texture handle
/// that is not the active swap chain's embedded target.
fn token(value: usize) -> *mut c_void {
    std::ptr::without_provenance_mut(value)
}

/// The hidden top-level Win32 window the hardware-gated swap-chain body uses.
#[cfg(windows)]
mod window {
    use std::ffi::{c_int, c_void};
    use std::sync::atomic::{AtomicU32, Ordering};

    static NEXT_WINDOW: AtomicU32 = AtomicU32::new(0);

    #[repr(C)]
    struct Rect {
        left: c_int,
        top: c_int,
        right: c_int,
        bottom: c_int,
    }

    #[repr(C)]
    struct WndClassExW {
        cb_size: u32,
        style: u32,
        wnd_proc: unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> isize,
        cls_extra: c_int,
        wnd_extra: c_int,
        instance: *mut c_void,
        icon: *mut c_void,
        cursor: *mut c_void,
        background: *mut c_void,
        menu_name: *const u16,
        class_name: *const u16,
        icon_small: *mut c_void,
    }

    #[cfg(target_pointer_width = "64")]
    const _: () = assert!(std::mem::size_of::<WndClassExW>() == 80);

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterClassExW(class: *const WndClassExW) -> u16;
        fn CreateWindowExW(
            ex_style: u32,
            class_name: *const u16,
            window_name: *const u16,
            style: u32,
            x: c_int,
            y: c_int,
            width: c_int,
            height: c_int,
            parent: *mut c_void,
            menu: *mut c_void,
            instance: *mut c_void,
            param: *mut c_void,
        ) -> *mut c_void;
        fn DestroyWindow(hwnd: *mut c_void) -> i32;
        fn UnregisterClassW(class_name: *const u16, instance: *mut c_void) -> i32;
        fn GetClientRect(hwnd: *mut c_void, rect: *mut Rect) -> i32;
        fn MonitorFromWindow(hwnd: *mut c_void, flags: u32) -> *mut c_void;
        fn DefWindowProcW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> isize;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: *mut c_void,
        msg: u32,
        wparam: usize,
        lparam: isize,
    ) -> isize {
        // SAFETY: plain forwarding to the default window procedure.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    /// A live hidden top-level window; `None` when the host cannot create one.
    pub(super) struct HiddenWindow {
        hwnd: *mut c_void,
        instance: *mut c_void,
        class_name: Vec<u16>,
    }

    impl HiddenWindow {
        pub(super) fn create() -> Option<Self> {
            // SAFETY: `GetModuleHandleW(NULL)` returns this module's instance.
            let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
            assert!(!instance.is_null(), "GetModuleHandleW(NULL) failed");
            let index = NEXT_WINDOW.fetch_add(1, Ordering::Relaxed);
            let class_name = wide(&format!("obs-graphics-d3d11-swapchain-test-{index}"));
            let class = WndClassExW {
                cb_size: u32::try_from(std::mem::size_of::<WndClassExW>()).unwrap(),
                style: 0,
                wnd_proc,
                cls_extra: 0,
                wnd_extra: 0,
                instance,
                icon: std::ptr::null_mut(),
                cursor: std::ptr::null_mut(),
                background: std::ptr::null_mut(),
                menu_name: std::ptr::null(),
                class_name: class_name.as_ptr(),
                icon_small: std::ptr::null_mut(),
            };
            // SAFETY: `class` is a fully initialized WNDCLASSEXW for the call.
            let atom = unsafe { RegisterClassExW(&class) };
            if atom == 0 {
                eprintln!("skipping hardware swap-chain assertions: RegisterClassExW failed");
                return None;
            }
            let title = wide("obs-graphics-d3d11-swapchain-test");
            // WS_OVERLAPPEDWINDOW without WS_VISIBLE: a hidden top-level window.
            const WS_OVERLAPPEDWINDOW: u32 = 0x00cf_0000;
            // SAFETY: NUL-terminated wide strings, live module instance.
            let hwnd = unsafe {
                CreateWindowExW(
                    0,
                    class_name.as_ptr(),
                    title.as_ptr(),
                    WS_OVERLAPPEDWINDOW,
                    0,
                    0,
                    320,
                    240,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    instance,
                    std::ptr::null_mut(),
                )
            };
            if hwnd.is_null() {
                // SAFETY: the class was registered above in this module.
                unsafe { UnregisterClassW(class_name.as_ptr(), instance) };
                eprintln!("skipping hardware swap-chain assertions: CreateWindowExW failed");
                return None;
            }
            Some(Self {
                hwnd,
                instance,
                class_name,
            })
        }

        pub(super) fn hwnd(&self) -> *mut c_void {
            self.hwnd
        }

        /// The window's client rectangle `(right, bottom)`.
        pub(super) fn client_size(&self) -> (u32, u32) {
            let mut rect = Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            // SAFETY: `hwnd` is live and `rect` is a valid out-param.
            let ok = unsafe { GetClientRect(self.hwnd, &mut rect) };
            assert!(ok != 0, "GetClientRect failed on the test window");
            (rect.right.max(0) as u32, rect.bottom.max(0) as u32)
        }

        /// `MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)`.
        pub(super) fn monitor(&self) -> *mut c_void {
            // SAFETY: `hwnd` is live; MONITOR_DEFAULTTONEAREST is 2.
            unsafe { MonitorFromWindow(self.hwnd, 2) }
        }
    }

    impl Drop for HiddenWindow {
        fn drop(&mut self) {
            // SAFETY: both handles were created by `create` and are released once.
            unsafe {
                DestroyWindow(self.hwnd);
                UnregisterClassW(self.class_name.as_ptr(), self.instance);
            }
        }
    }
}

#[test]
fn null_handles_return_documented_values() {
    isolated(
        module_path!(),
        "null_handles_return_documented_values",
        || {
            let exports = Exports::load(dll::load());
            let allocs_before = live_allocs();
            call_null_handles(&exports);
            assert_eq!(
                live_allocs(),
                allocs_before,
                "the NULL-handle exports must not allocate"
            );
        },
    );
}

fn call_null_handles(exports: &Exports) {
    let null: *mut c_void = std::ptr::null_mut();
    let init = GsInitData {
        window: GsWindow {
            hwnd: std::ptr::null_mut(),
        },
        cx: 64,
        cy: 64,
        num_backbuffers: 2,
        format: GS_BGRA,
        zsformat: GS_Z24_S8,
        adapter: 0,
    };
    // SAFETY: every call passes NULL handles, which the Rust arms document
    // as returning the zero value or doing nothing; `init` and the out-params
    // are valid stack values.
    unsafe {
        assert!(
            (exports.swapchain_create)(null, std::ptr::null()).is_null(),
            "device_swapchain_create(NULL, NULL) must return NULL"
        );
        assert!(
            (exports.swapchain_create)(null, &init).is_null(),
            "device_swapchain_create(NULL, &valid_init) must return NULL"
        );
        (exports.resize)(null, 100, 100);
        assert_eq!(
            (exports.get_color_space)(null),
            GS_CS_SRGB,
            "device_get_color_space(NULL) must return GS_CS_SRGB"
        );
        (exports.update_color_space)(null);

        let mut x = 7u32;
        let mut y = 9u32;
        (exports.get_size)(null, &mut x, &mut y);
        assert_eq!(
            (x, y),
            (0, 0),
            "device_get_size(NULL, &x, &y) must write 0, 0"
        );
        (exports.get_size)(null, std::ptr::null_mut(), std::ptr::null_mut());
        assert_eq!(
            (exports.get_width)(null),
            0,
            "device_get_width(NULL) must return 0"
        );
        assert_eq!(
            (exports.get_height)(null),
            0,
            "device_get_height(NULL) must return 0"
        );

        assert!(
            (exports.zstencil_create)(null, 64, 64, GS_Z24_S8).is_null(),
            "device_zstencil_create(NULL, ...) must return NULL"
        );
        (exports.zstencil_destroy)(null);
        (exports.swapchain_destroy)(null);

        (exports.set_render_target)(null, null, null);
        (exports.set_render_target_with_color_space)(null, null, null, GS_CS_709_EXTENDED);
        assert!(
            (exports.get_render_target)(null).is_null(),
            "device_get_render_target(NULL) must return NULL"
        );
        assert!(
            (exports.get_zstencil_target)(null).is_null(),
            "device_get_zstencil_target(NULL) must return NULL"
        );
        (exports.enable_framebuffer_srgb)(null, true);
        assert!(
            !(exports.framebuffer_srgb_enabled)(null),
            "device_framebuffer_srgb_enabled(NULL) must return false"
        );

        (exports.begin_frame)(null);
        (exports.begin_scene)(null);
        (exports.end_scene)(null);
        (exports.load_swapchain)(null, null);
        (exports.clear)(null, 7, std::ptr::null(), 1.0, 0);
        assert!(
            !(exports.is_present_ready)(null),
            "device_is_present_ready(NULL) must return false"
        );
        (exports.present)(null);
        (exports.flush)(null);
        assert!(
            !(exports.is_monitor_hdr)(null, null),
            "device_is_monitor_hdr(NULL, NULL) must return false"
        );
    }
}

#[test]
fn device_without_swapchain_matches_c() {
    isolated(module_path!(), "device_without_swapchain_matches_c", || {
        let exports = Exports::load(dll::load());
        let allocs_before = live_allocs();
        let Some(device) = create_device(&exports) else {
            return;
        };
        // SAFETY: `device` came from `device_create` as GS_SUCCESS and is
        // destroyed at the end; every call passes valid out-params or
        // NULL where documented.
        unsafe {
            assert_eq!(
                (exports.get_color_space)(device),
                GS_CS_SRGB,
                "a new device's render-target color space is GS_CS_SRGB"
            );
            assert!(
                !(exports.framebuffer_srgb_enabled)(device),
                "sRGB starts disabled"
            );

            let mut x = 7u32;
            let mut y = 9u32;
            (exports.get_size)(device, &mut x, &mut y);
            assert_eq!(
                (x, y),
                (0, 0),
                "device_get_size without a swap chain writes 0, 0"
            );
            assert_eq!((exports.get_width)(device), 0);
            assert_eq!((exports.get_height)(device), 0);
            assert!(
                !(exports.is_present_ready)(device),
                "no swap chain means not present-ready"
            );

            (exports.resize)(device, 100, 100);
            (exports.update_color_space)(device);
            (exports.clear)(
                device,
                GS_CLEAR_COLOR | GS_CLEAR_DEPTH | GS_CLEAR_STENCIL,
                std::ptr::null(),
                1.0,
                0,
            );
            (exports.begin_frame)(device);
            (exports.begin_scene)(device);
            (exports.clear)(
                device,
                GS_CLEAR_DEPTH | GS_CLEAR_STENCIL,
                std::ptr::null(),
                1.0,
                0,
            );
            (exports.end_scene)(device);
            (exports.present)(device);
            (exports.flush)(device);
            (exports.load_swapchain)(device, std::ptr::null_mut());

            (exports.set_render_target)(device, std::ptr::null_mut(), std::ptr::null_mut());
            assert!(
                (exports.get_render_target)(device).is_null(),
                "binding (NULL, NULL) with no swap chain leaves the render target NULL"
            );
            assert!(
                (exports.get_zstencil_target)(device).is_null(),
                "binding (NULL, NULL) with no swap chain leaves the zstencil target NULL"
            );
            (exports.set_render_target)(device, token(0x1234), std::ptr::null_mut());
            assert!(
                (exports.get_render_target)(device).is_null(),
                "a non-2D texture token is rejected without changing the target"
            );
            assert!((exports.get_zstencil_target)(device).is_null());

            (exports.enable_framebuffer_srgb)(device, true);
            assert!(
                (exports.framebuffer_srgb_enabled)(device),
                "enabling framebuffer sRGB stores true"
            );
            (exports.enable_framebuffer_srgb)(device, false);
            assert!(
                !(exports.framebuffer_srgb_enabled)(device),
                "disabling framebuffer sRGB stores false"
            );
            (exports.enable_framebuffer_srgb)(device, false);
            assert!(!(exports.framebuffer_srgb_enabled)(device));

            assert!(
                !(exports.is_monitor_hdr)(device, std::ptr::null_mut()),
                "a NULL monitor is not HDR"
            );

            (exports.destroy)(device);
        }
        assert_eq!(
            live_allocs(),
            allocs_before,
            "creating and destroying the device balances libobs allocations"
        );
    });
}

#[test]
fn device_zstencil_create_and_destroy_on_device() {
    isolated(
        module_path!(),
        "device_zstencil_create_and_destroy_on_device",
        || {
            let exports = Exports::load(dll::load());
            let allocs_before = live_allocs();
            let Some(device) = create_device(&exports) else {
                return;
            };
            // SAFETY: `device` came from `device_create` as GS_SUCCESS and is
            // destroyed at the end; every created zstencil is destroyed before
            // the device.
            unsafe {
                let zs = (exports.zstencil_create)(device, 64, 64, GS_Z24_S8);
                assert!(!zs.is_null(), "a 64x64 GS_Z24_S8 depth-stencil");
                (exports.zstencil_destroy)(zs);

                assert!(
                    (exports.zstencil_create)(device, 64, 64, GS_ZS_NONE).is_null(),
                    "GS_ZS_NONE maps to DXGI_FORMAT_UNKNOWN and CreateTexture2D fails"
                );
                assert!(
                    (exports.zstencil_create)(device, 0, 64, GS_Z24_S8).is_null(),
                    "zero width fails CreateTexture2D"
                );
                assert!(
                    (exports.zstencil_create)(device, 64, 0, GS_Z24_S8).is_null(),
                    "zero height fails CreateTexture2D"
                );

                (exports.destroy)(device);
            }
            assert_eq!(
                live_allocs(),
                allocs_before,
                "creating and destroying the depth-stencil balances libobs allocations"
            );
        },
    );
}

#[test]
fn hardware_swapchain_lifecycle() {
    isolated(module_path!(), "hardware_swapchain_lifecycle", || {
        let exports = Exports::load(dll::load());
        let allocs_before = live_allocs();
        let Some(device) = create_device(&exports) else {
            return;
        };
        let Some(window) = window::HiddenWindow::create() else {
            // SAFETY: `device` is a live handle from `device_create`.
            unsafe { (exports.destroy)(device) };
            return;
        };
        let Some(second_window) = window::HiddenWindow::create() else {
            // SAFETY: `device` is a live handle from `device_create`.
            unsafe { (exports.destroy)(device) };
            return;
        };
        let (cx, cy) = window.client_size();
        assert!(cx > 0 && cy > 0, "the hidden window has a client area");
        let (cx2, cy2) = second_window.client_size();
        assert!(
            cx2 > 0 && cy2 > 0,
            "the second hidden window has a client area"
        );
        let init = GsInitData {
            window: GsWindow {
                hwnd: window.hwnd(),
            },
            cx,
            cy,
            num_backbuffers: 2,
            format: GS_BGRA,
            zsformat: GS_Z24_S8,
            adapter: 0,
        };
        let init2 = GsInitData {
            window: GsWindow {
                hwnd: second_window.hwnd(),
            },
            cx: cx2,
            cy: cy2,
            ..init
        };
        let swapchain =
            create_and_load_swapchain(&exports, device, window.monitor(), &init, (cx, cy));
        render_first_frame(&exports, device);
        resize_and_switch_swapchains(&exports, device, swapchain, &init2, (cx, cy), (cx2, cy2));
        drop(window);
        drop(second_window);
        assert_eq!(
            live_allocs(),
            allocs_before,
            "destroying every swap chain, the depth-stencil and the device balances allocations"
        );
    });
}

fn create_and_load_swapchain(
    exports: &Exports,
    device: *mut c_void,
    monitor: *mut c_void,
    init: &GsInitData,
    (cx, cy): (u32, u32),
) -> *mut c_void {
    // SAFETY: `device` came from `device_create` as GS_SUCCESS; `init` and the
    // NULL-window copy are valid descriptors.
    unsafe {
        let null_window = GsInitData {
            window: GsWindow {
                hwnd: std::ptr::null_mut(),
            },
            ..*init
        };
        assert!(
            (exports.swapchain_create)(device, &null_window).is_null(),
            "a NULL HWND fails CreateSwapChain and returns NULL"
        );

        let swapchain = (exports.swapchain_create)(device, init);
        assert!(
            !swapchain.is_null(),
            "device_swapchain_create must return a swap chain"
        );

        let mut x = 7u32;
        let mut y = 9u32;
        (exports.get_size)(device, &mut x, &mut y);
        assert_eq!((x, y), (0, 0), "a created swap chain is not active yet");
        assert!(!(exports.is_present_ready)(device));

        (exports.load_swapchain)(device, swapchain);
        assert!(
            (exports.get_render_target)(device).is_null(),
            "the embedded swap-chain target is hidden"
        );
        assert!(
            (exports.get_zstencil_target)(device).is_null(),
            "the embedded swap-chain zstencil is hidden"
        );
        (exports.get_size)(device, &mut x, &mut y);
        assert_eq!((x, y), (cx, cy), "the loaded swap chain reports its size");
        assert_eq!((exports.get_width)(device), cx);
        assert_eq!((exports.get_height)(device), cy);

        let hdr = (exports.is_monitor_hdr)(device, monitor);
        let space = (exports.get_color_space)(device);
        if hdr {
            assert!(
                space == GS_CS_709_SCRGB || space == GS_CS_SRGB,
                "an HDR monitor selects scRGB or an SDR fallback, got {space}"
            );
        } else {
            assert!(
                space == GS_CS_SRGB || space == GS_CS_SRGB_16F,
                "an SDR monitor selects sRGB or 16F, got {space}"
            );
        }
        (exports.update_color_space)(device);
        swapchain
    }
}

fn render_first_frame(exports: &Exports, device: *mut c_void) {
    // SAFETY: `device` is a live device with the first swap chain loaded.
    unsafe {
        let color = Vec4 {
            x: 0.1,
            y: 0.2,
            z: 0.3,
            w: 1.0,
        };
        (exports.begin_frame)(device);
        (exports.begin_scene)(device);
        (exports.clear)(
            device,
            GS_CLEAR_COLOR | GS_CLEAR_DEPTH | GS_CLEAR_STENCIL,
            &color,
            1.0,
            0,
        );
        (exports.set_render_target_with_color_space)(
            device,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            GS_CS_709_EXTENDED,
        );
        assert_eq!(
            (exports.get_color_space)(device),
            GS_CS_709_EXTENDED,
            "re-binding the same pair follows the argument's color space"
        );
        (exports.set_render_target)(device, std::ptr::null_mut(), std::ptr::null_mut());
        assert_eq!(
            (exports.get_color_space)(device),
            GS_CS_SRGB,
            "device_set_render_target passes GS_CS_SRGB, not the previous space"
        );
        (exports.set_render_target_with_color_space)(
            device,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            GS_CS_SRGB,
        );
        assert_eq!((exports.get_color_space)(device), GS_CS_SRGB);

        (exports.enable_framebuffer_srgb)(device, true);
        let black = Vec4 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        };
        (exports.clear)(device, GS_CLEAR_COLOR, &black, 1.0, 0);
        (exports.enable_framebuffer_srgb)(device, false);
        (exports.end_scene)(device);
        (exports.present)(device);
        (exports.flush)(device);

        let mut ready = false;
        for _ in 0..200 {
            if (exports.is_present_ready)(device) {
                ready = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(ready, "the waitable is signaled after a presented frame");
    }
}

fn resize_and_switch_swapchains(
    exports: &Exports,
    device: *mut c_void,
    swapchain: *mut c_void,
    init2: &GsInitData,
    (cx, cy): (u32, u32),
    (cx2, cy2): (u32, u32),
) {
    // SAFETY: `device` is a live device; `swapchain` is its loaded chain and
    // every created swap chain, depth-stencil and the device are destroyed
    // before this function returns.
    unsafe {
        let mut x = 7u32;
        let mut y = 9u32;
        (exports.resize)(device, 160, 120);
        (exports.get_size)(device, &mut x, &mut y);
        assert_eq!((x, y), (160, 120), "device_resize updates the size");
        let color = Vec4 {
            x: 0.1,
            y: 0.2,
            z: 0.3,
            w: 1.0,
        };
        (exports.clear)(device, GS_CLEAR_COLOR, &color, 1.0, 0);
        (exports.present)(device);

        (exports.resize)(device, 0, 0);
        (exports.get_size)(device, &mut x, &mut y);
        assert_eq!(
            (x, y),
            (cx, cy),
            "device_resize(0, 0) fills from GetClientRect"
        );
        (exports.update_color_space)(device);

        // Standalone depth-stencil bound alongside the swap-chain target.
        let zs = (exports.zstencil_create)(device, 64, 64, GS_Z24_S8);
        assert!(!zs.is_null());
        (exports.set_render_target)(device, std::ptr::null_mut(), zs);
        assert!(
            (exports.get_render_target)(device).is_null(),
            "a NULL texture with an active swap chain binds the embedded target"
        );
        assert_eq!(
            (exports.get_zstencil_target)(device),
            zs,
            "a standalone zstencil stays visible"
        );
        // The 3-argument export passes GS_CS_SRGB for a standalone
        // depth-stencil paired with the embedded swap-chain target too.
        (exports.set_render_target_with_color_space)(
            device,
            std::ptr::null_mut(),
            zs,
            GS_CS_709_EXTENDED,
        );
        assert_eq!(
            (exports.get_color_space)(device),
            GS_CS_709_EXTENDED,
            "re-binding the same pair follows the argument's color space"
        );
        (exports.set_render_target)(device, std::ptr::null_mut(), zs);
        assert_eq!(
            (exports.get_color_space)(device),
            GS_CS_SRGB,
            "device_set_render_target passes GS_CS_SRGB with a standalone zstencil"
        );
        (exports.clear)(
            device,
            GS_CLEAR_DEPTH | GS_CLEAR_STENCIL,
            std::ptr::null(),
            1.0,
            0,
        );
        (exports.set_render_target)(device, std::ptr::null_mut(), std::ptr::null_mut());
        assert!((exports.get_render_target)(device).is_null());
        assert!((exports.get_zstencil_target)(device).is_null());

        // A second swap chain can be created and switched in and out.
        // Flip-model swap chains allow only one chain per HWND, so the
        // second chain is created for its own hidden window.
        let swapchain2 = (exports.swapchain_create)(device, init2);
        assert!(!swapchain2.is_null(), "second swap chain");
        (exports.load_swapchain)(device, swapchain2);
        (exports.get_size)(device, &mut x, &mut y);
        assert_eq!((x, y), (cx2, cy2), "the second swap chain reports its size");
        (exports.load_swapchain)(device, swapchain);
        (exports.load_swapchain)(device, std::ptr::null_mut());
        assert!(
            !(exports.is_present_ready)(device),
            "unloading the swap chain makes present not ready"
        );

        // Destroying the active swap chain deactivates it.
        (exports.load_swapchain)(device, swapchain2);
        (exports.swapchain_destroy)(swapchain2);
        assert!(!(exports.is_present_ready)(device));
        assert!((exports.get_render_target)(device).is_null());

        (exports.zstencil_destroy)(zs);
        (exports.swapchain_destroy)(swapchain);
        (exports.swapchain_destroy)(std::ptr::null_mut());
        (exports.destroy)(device);
    }
}
