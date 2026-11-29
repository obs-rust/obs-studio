//! Safe core of `libobs/obs-source-async-texture-size.c.h`: what
//! `async_tick()`, the deinterlace update,
//! `obs_source_set_video_frame_internal()` and
//! `obs_source_show_preloaded_video()` run to decide whether an async frame
//! needs new textures, and rebuild them: the hidden
//! `set_async_texture_size()` (declared in `obs-internal.h` without
//! `EXPORT`) and its step `init_gpu_conversion()`.
//!
//! - [`set_async_texture_size`]: the frame's convert type
//!   ([`conversion_plan::convert_type`]); the source's `async_width`,
//!   `async_height`, `async_format`, `async_full_range` and `async_trc`
//!   against the frame's ([`async_upload::texture_changed`]): unchanged
//!   returns true with nothing else read or called. Changed: the frame's five
//!   values stored; the graphics context entered; every async texture and
//!   previous texture (all [`MAX_AV_PLANES`]) destroyed and set NULL, then
//!   both texrenders destroyed and set NULL; the colour format
//!   (`convert_video_format()` of the frame's format and transfer); the GPU
//!   conversion when the convert type tries it ([`async_upload::tries_gpu`])
//!   and [`init_gpu_conversion`] succeeds, stored in `async_gpu_conversion`;
//!   with it a texrender of that format ([`GS_ZS_NONE`]) and a
//!   [`GS_DYNAMIC`] texture per channel at the stored converted size and
//!   format (`async_channel_count` read before each), without it one
//!   [`GS_DYNAMIC`] texture at the frame's size. Then the deinterlace
//!   texture size when deinterlacing is enabled, the context left, and
//!   whether the first texture exists.
//! - [`init_gpu_conversion`]: the conversion plan of the frame
//!   ([`conversion_plan::plan`]); convert type none returns false; else each
//!   channel's converted width, then each height, then each texture format,
//!   then the channel count stored, and true.
//!
//! Every decision is [`async_upload`] or [`conversion_plan`]. The source's
//! fields, the frame, `convert_video_format()`, `deinterlacing_enabled()`,
//! `set_deinterlace_texture_size()` and every graphics call stay C, reached
//! through the [`Host`] trait one access at a time, each where the C made
//! it.
//!
//! The C's assert (convert type none reaching [`init_gpu_conversion`]) is
//! compiled out of the release builds (`NDEBUG`); this does what those
//! builds do. Intentional difference from C: a channel count above
//! [`MAX_AV_PLANES`] (the plan has at most four) stops the texture loop
//! there, where the C would write past the source's arrays.

#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

/// `MAX_AV_PLANES`: the source's textures and previous textures.
pub const MAX_AV_PLANES: usize = 8;

/// `GS_ZS_NONE` (`enum gs_zstencil_format`).
pub const GS_ZS_NONE: i32 = 0;

/// `GS_DYNAMIC`: the texture flag of every async texture.
pub const GS_DYNAMIC: u32 = 1 << 1;

/// The source's fields, the frame and the graphics calls the rebuild
/// makes, in the C's terms.
pub trait Host {
    /// A live, non-null source.
    type Source: Copy;
    /// A live, non-null frame.
    type Frame: Copy;
    /// A non-null `gs_texture_t *`.
    type Texture: Copy;
    /// A non-null `gs_texrender_t *`.
    type Texrender: Copy;

    /// `frame->width`.
    fn frame_width(&self, frame: Self::Frame) -> u32;
    /// `frame->height`.
    fn frame_height(&self, frame: Self::Frame) -> u32;
    /// `frame->format`, as `int`.
    fn frame_format(&self, frame: Self::Frame) -> i32;
    /// `frame->full_range`.
    fn frame_full_range(&self, frame: Self::Frame) -> bool;
    /// `frame->trc`.
    fn frame_trc(&self, frame: Self::Frame) -> u8;
    /// `source->async_width`.
    fn async_width(&self, source: Self::Source) -> u32;
    /// `source->async_height`.
    fn async_height(&self, source: Self::Source) -> u32;
    /// `source->async_format`, as `int`.
    fn async_format(&self, source: Self::Source) -> i32;
    /// `source->async_full_range`.
    fn async_full_range(&self, source: Self::Source) -> bool;
    /// `source->async_trc`.
    fn async_trc(&self, source: Self::Source) -> u8;
    /// `source->async_width = width`.
    fn set_async_width(&self, source: Self::Source, width: u32);
    /// `source->async_height = height`.
    fn set_async_height(&self, source: Self::Source, height: u32);
    /// `source->async_format = format`.
    fn set_async_format(&self, source: Self::Source, format: i32);
    /// `source->async_full_range = full_range`.
    fn set_async_full_range(&self, source: Self::Source, full_range: bool);
    /// `source->async_trc = trc`.
    fn set_async_trc(&self, source: Self::Source, trc: u8);
    /// `gs_enter_context(obs->video.graphics)`.
    fn enter_context(&self);
    /// `source->async_textures[plane]`; `None` is NULL.
    fn texture(&self, source: Self::Source, plane: usize) -> Option<Self::Texture>;
    /// `source->async_textures[plane] = tex`.
    fn set_texture(&self, source: Self::Source, plane: usize, tex: Option<Self::Texture>);
    /// `source->async_prev_textures[plane]`.
    fn prev_texture(&self, source: Self::Source, plane: usize) -> Option<Self::Texture>;
    /// `source->async_prev_textures[plane] = tex`.
    fn set_prev_texture(&self, source: Self::Source, plane: usize, tex: Option<Self::Texture>);
    /// `gs_texture_destroy(tex)`, NULL included.
    fn texture_destroy(&self, tex: Option<Self::Texture>);
    /// `source->async_texrender`.
    fn texrender(&self, source: Self::Source) -> Option<Self::Texrender>;
    /// `source->async_prev_texrender`.
    fn prev_texrender(&self, source: Self::Source) -> Option<Self::Texrender>;
    /// `source->async_texrender = texrender`.
    fn set_texrender(&self, source: Self::Source, texrender: Option<Self::Texrender>);
    /// `source->async_prev_texrender = texrender`.
    fn set_prev_texrender(&self, source: Self::Source, texrender: Option<Self::Texrender>);
    /// `gs_texrender_destroy(texrender)`, NULL included.
    fn texrender_destroy(&self, texrender: Option<Self::Texrender>);
    /// `convert_video_format(format, trc)` (`obs-internal.h`), as `int`.
    fn convert_video_format(&self, format: i32, trc: u8) -> i32;
    /// `source->async_convert_width[channel] = width`.
    fn set_async_convert_width(&self, source: Self::Source, channel: usize, width: u32);
    /// `source->async_convert_height[channel] = height`.
    fn set_async_convert_height(&self, source: Self::Source, channel: usize, height: u32);
    /// `source->async_texture_formats[channel] = format`.
    fn set_async_texture_format(&self, source: Self::Source, channel: usize, format: i32);
    /// `source->async_channel_count = count`.
    fn set_async_channel_count(&self, source: Self::Source, count: i32);
    /// `source->async_channel_count`.
    fn async_channel_count(&self, source: Self::Source) -> i32;
    /// `source->async_convert_width[channel]`.
    fn async_convert_width(&self, source: Self::Source, channel: usize) -> u32;
    /// `source->async_convert_height[channel]`.
    fn async_convert_height(&self, source: Self::Source, channel: usize) -> u32;
    /// `source->async_texture_formats[channel]`, as `int`.
    fn async_texture_format(&self, source: Self::Source, channel: usize) -> i32;
    /// `source->async_gpu_conversion = gpu_conversion`.
    fn set_async_gpu_conversion(&self, source: Self::Source, gpu_conversion: bool);
    /// `gs_texrender_create(format, zsformat)`; `None` is NULL.
    fn texrender_create(&self, format: i32, zsformat: i32) -> Option<Self::Texrender>;
    /// `gs_texture_create(width, height, format, levels, NULL, flags)`;
    /// `None` is NULL.
    fn texture_create(
        &self,
        width: u32,
        height: u32,
        format: i32,
        levels: u32,
        flags: u32,
    ) -> Option<Self::Texture>;
    /// `deinterlacing_enabled(source)`.
    fn deinterlacing_enabled(&self, source: Self::Source) -> bool;
    /// `set_deinterlace_texture_size(source)`.
    fn set_deinterlace_texture_size(&self, source: Self::Source);
    /// `gs_leave_context()`.
    fn leave_context(&self);
}

/// `init_gpu_conversion(source, frame)`.
pub fn init_gpu_conversion<H: Host>(host: &H, source: H::Source, frame: H::Frame) -> bool {
    let _ = (host, source, frame);
    todo!("init_gpu_conversion")
}

/// `set_async_texture_size(source, frame)`.
pub fn set_async_texture_size<H: Host>(host: &H, source: H::Source, frame: H::Frame) -> bool {
    let _ = (host, source, frame);
    todo!("set_async_texture_size")
}
