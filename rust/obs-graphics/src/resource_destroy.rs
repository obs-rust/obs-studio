//! `libobs/graphics/graphics-resource-destroy.c.h`: the five resource destroy
//! entry points. The core decides the context check, the null check, the GPU
//! memory removal and the device destroy, in the C order. Every graphics call
//! and log line goes through [`Host`].

use core::ffi::c_void;
use core::ptr::NonNull;

/// One of the resource kinds the five entry points destroy.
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

    /// `blog(LOG_DEBUG, "%s: called while not in a graphics context", function)`.
    fn no_context(&mut self, function: &str);

    /// `gs_memory_destroyed(context, resource)`.
    fn memory_destroyed(&mut self, resource: NonNull<c_void>);

    /// The device export named by `kind`.
    fn destroy(&mut self, kind: Kind, resource: NonNull<c_void>);
}

/// Destroy one resource, in the C order: context, null, GPU memory, device.
pub fn destroy<H: Host + ?Sized>(host: &mut H, kind: Kind, resource: Option<NonNull<c_void>>) {
    let _ = (host, kind, resource);
    todo!()
}
