//! Pure, device-free helpers of the D3D11 device-loss rebuild: the object
//! registry, the device-lost HRESULT test and the post-rebuild state reset
//! list, verbatim from `libobs-d3d11/d3d11-subsystem.hpp:350-376` and
//! `libobs-d3d11/d3d11-rebuild.cpp.hpp:422-613`.
//!
//! Only `core` is used here: no sibling or crate imports, no `#[no_mangle]`
//! and no `unsafe`. `rust/obs-graphics-d3d11/tests/d3d11/pure.rs` includes
//! this exact file with `#[path]` so Tier 1 tests call the production code
//! without linking the crate rlib, whose exports CGU would duplicate the
//! `obs-graphics` and `obs-c-oracle` symbols in `obs-tests-graphics`.

use core::ffi::{CStr, c_int, c_void};

/// `DXGI_ERROR_DEVICE_REMOVED` / `DXGI_ERROR_DEVICE_RESET`
/// (`shared/winerror.h:59351,59370`).
pub const DXGI_ERROR_DEVICE_REMOVED: i32 = 0x887a_0005u32 as i32;
pub const DXGI_ERROR_DEVICE_RESET: i32 = 0x887a_0007u32 as i32;

/// `D3D11_PRIMITIVE_TOPOLOGY_UNDEFINED` (`d3d11.h`), the topology C resets
/// to after a rebuild (`d3d11-rebuild.cpp.hpp:586`).
pub const D3D11_PRIMITIVE_TOPOLOGY_UNDEFINED: i32 = 0;

/// `GS_CS_SRGB` (`libobs/graphics/graphics.h`).
pub const GS_CS_SRGB: c_int = 0;

/// C's `gs_type` (`d3d11-subsystem.hpp:350-364`) minus `gs_duplicator`,
/// whose rebuild the port does not implement. Discriminants equal the
/// oracle's enum values.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjKind {
    VertexBuffer = 0,
    IndexBuffer = 1,
    Texture2d = 2,
    ZStencil = 3,
    StageSurface = 4,
    SamplerState = 5,
    VertexShader = 6,
    PixelShader = 7,
    SwapChain = 9,
    Timer = 10,
    TimerRange = 11,
    Texture3d = 12,
}

/// C's intrusive `gs_obj` link, flattened into a registry entry: the object
/// kind and the stable heap pointer of the handle.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ObjEntry {
    pub kind: ObjKind,
    pub ptr: *mut c_void,
}

/// C's `gs_obj` list (`d3d11-subsystem.cpp.hpp:37-45` inserts at the head):
/// registration pushes back, so a reverse iteration is C's list order -
/// newest object first - which is the release and rebuild order
/// (`d3d11-rebuild.cpp.hpp:435-613`).
#[derive(Debug, Default)]
pub struct ObjRegistry {
    entries: Vec<ObjEntry>,
}

impl ObjRegistry {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Registers a fully created object. Called only after creation
    /// succeeded, so a failed create leaves no entry behind.
    pub fn register(&mut self, kind: ObjKind, ptr: *mut c_void) {
        self.entries.push(ObjEntry { kind, ptr });
    }

    /// Removes the first entry holding `ptr`; `false` when it was not
    /// registered (already destroyed, or a token this backend never made).
    pub fn unregister(&mut self, ptr: *mut c_void) -> bool {
        if let Some(index) = self.entries.iter().position(|entry| entry.ptr == ptr) {
            self.entries.remove(index);
            true
        } else {
            false
        }
    }

    /// C's list order: newest registration first.
    pub fn iter_rev(&self) -> impl DoubleEndedIterator<Item = &ObjEntry> {
        self.entries.iter().rev()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[allow(
        dead_code,
        reason = "the registry's emptiness is part of its API; the rebuild \
                  pass only needs `len` and the reverse iterator"
    )]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// `device_present`'s rebuild trigger (`d3d11-rebuild.cpp.hpp:2551-2553`):
/// only a removed or reset device is rebuilt.
pub fn is_device_lost(hr: i32) -> bool {
    hr == DXGI_ERROR_DEVICE_REMOVED || hr == DXGI_ERROR_DEVICE_RESET
}

/// C's list order for the release and rebuild passes: newest object first.
pub fn reverse_creation_order(entries: &[ObjEntry]) -> Vec<ObjEntry> {
    entries.iter().rev().copied().collect()
}

/// The device state `RebuildDevice` resets after the rebuild pass
/// (`d3d11-rebuild.cpp.hpp:572-591`). Each field is the flag or value the
/// reset applies; `rebuild.rs` walks it so the list stays testable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResetPlan {
    /// `curRenderTarget = nullptr`.
    pub clear_render_target: bool,
    /// `curZStencilBuffer = nullptr`.
    pub clear_zstencil: bool,
    /// `curRenderSide = 0`.
    pub render_side: c_int,
    /// `curTextures[i] = nullptr` for every slot.
    pub clear_textures: bool,
    /// `curSamplers[i] = nullptr` for every slot.
    pub clear_samplers: bool,
    /// `curVertexBuffer` / `curIndexBuffer` / `curVertexShader` /
    /// `curPixelShader` cleared.
    pub clear_bindings: bool,
    /// `lastVertexBuffer` / `lastVertexShader` cleared.
    pub clear_last_bindings: bool,
    /// `pipelineState` bound textures, samplers, render target and shader
    /// state cleared.
    pub reset_pipeline_state: bool,
    /// `curSwapChain = nullptr` (and the embedded swap target/zstencil
    /// tokens).
    pub clear_swap_chain: bool,
    /// `curToplogy = D3D11_PRIMITIVE_TOPOLOGY_UNDEFINED`.
    pub topology: i32,
    /// `zstencilStateChanged = rasterStateChanged = blendStateChanged =
    /// true`.
    pub mark_states_changed: bool,
    /// `curDepthStencilState` / `curRasterState` / `curBlendState` cleared.
    pub clear_state_objects: bool,
}

/// The reset `RebuildDevice` applies after its rebuild pass.
pub fn reset_plan() -> ResetPlan {
    ResetPlan {
        clear_render_target: true,
        clear_zstencil: true,
        render_side: 0,
        clear_textures: true,
        clear_samplers: true,
        clear_bindings: true,
        clear_last_bindings: true,
        reset_pipeline_state: true,
        clear_swap_chain: true,
        topology: D3D11_PRIMITIVE_TOPOLOGY_UNDEFINED,
        mark_states_changed: true,
        clear_state_objects: true,
    }
}

/// C's rebuild warning (`d3d11-rebuild.cpp.hpp:427`), verbatim including
/// the two spaces.
pub const LOG_REBUILDING: &CStr = c"Device Remove/Reset!  Rebuilding all assets...";
/// `bcrash("Failed to recreate D3D11: %s", error)` (`:608`) as a log line.
pub const LOG_REBUILD_FAILED: &CStr = c"Failed to recreate D3D11: %s";
/// `bcrash("Failed to recreate D3D11: %s (%08lX)", ...)` (`:611`).
pub const LOG_REBUILD_FAILED_HR: &CStr = c"Failed to recreate D3D11: %s (%08lX)";
/// `HRError` message of a failed `D3D11CreateDevice` (`:511`).
pub const ERR_CREATE_DEVICE: &CStr = c"Failed to create device";
