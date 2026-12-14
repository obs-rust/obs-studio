//! `libobs/graphics/graphics-resource-destroy.c.h`: the five resource destroy
//! entry points. The core decides the context check, the null check, the GPU
//! memory removal and the device destroy, in the C order. Every graphics call
//! and log line goes through [`Host`].

use core::ffi::{CStr, c_void};
use core::ptr::NonNull;

/// One of the resource kinds the five entry points destroy.
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// `gs_texture_destroy()`: a 2D texture, with a GPU memory entry.
    Texture,
    /// `gs_voltexture_destroy()`: a volume texture, with a GPU memory entry.
    VolumeTexture,
    /// `gs_stagesurface_destroy()`: a stage surface, with a GPU memory entry.
    StageSurface,
    /// `gs_zstencil_destroy()`: a depth-stencil surface, with a GPU memory entry.
    ZStencil,
    /// `gs_swapchain_destroy()`: a swap chain, without a GPU memory entry.
    Swapchain,
}

impl Kind {
    /// The C entry point's name, as its context check logs it.
    #[must_use]
    pub const fn function(self) -> &'static str {
        match self {
            Self::Texture => "gs_texture_destroy",
            Self::VolumeTexture => "gs_voltexture_destroy",
            Self::StageSurface => "gs_stagesurface_destroy",
            Self::ZStencil => "gs_zstencil_destroy",
            Self::Swapchain => "gs_swapchain_destroy",
        }
    }

    /// The C entry point's name as a terminated string for the log adapter.
    #[must_use]
    pub const fn function_c(self) -> &'static CStr {
        match self {
            Self::Texture => c"gs_texture_destroy",
            Self::VolumeTexture => c"gs_voltexture_destroy",
            Self::StageSurface => c"gs_stagesurface_destroy",
            Self::ZStencil => c"gs_zstencil_destroy",
            Self::Swapchain => c"gs_swapchain_destroy",
        }
    }

    /// Whether the original removes the resource from the GPU memory table.
    #[must_use]
    pub const fn accounted(self) -> bool {
        !matches!(self, Self::Swapchain)
    }
}

/// The C side: the current context, its log, GPU memory table and device
/// destroy exports.
pub trait Host {
    /// Whether this thread currently has a graphics context.
    fn has_context(&self) -> bool;

    /// `blog(LOG_DEBUG, "%s: called while not in a graphics context", kind)`.
    fn no_context(&mut self, kind: Kind);

    /// `gs_memory_destroyed(context, resource)`.
    fn memory_destroyed(&mut self, resource: NonNull<c_void>);

    /// The device export named by `kind`.
    fn destroy(&mut self, kind: Kind, resource: NonNull<c_void>);
}

/// Destroy one resource, in the C order: context, null, GPU memory, device.
pub fn destroy<H: Host + ?Sized>(host: &mut H, kind: Kind, resource: Option<NonNull<c_void>>) {
    if !host.has_context() {
        host.no_context(kind);
        return;
    }
    let Some(resource) = resource else {
        return;
    };
    if kind.accounted() {
        host.memory_destroyed(resource);
    }
    host.destroy(kind, resource);
}
