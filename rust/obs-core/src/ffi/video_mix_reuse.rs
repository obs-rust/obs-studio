//! `obs_video_can_reuse_mix_texture()` over C-owned state: the core's mix
//! list and each mix's key fields and atomic `texture_rendered` flag, behind
//! the private adapters of `libobs/obs-video-mix-reuse-fields.c.h`. The
//! order of the key reads, the count, the walk and the write to `*idx` is the
//! safe core's ([`crate::video_mix_reuse::can_reuse_mix_texture`]).
use core::ffi::c_void;

/// `struct obs_core_video_mix`, opaque here.
pub type Mix = c_void;

unsafe extern "C" {
    fn obs_video_mix_reuse_count() -> usize;
    fn obs_video_mix_reuse_at(index: usize) -> *const Mix;
    fn obs_video_mix_reuse_view(mix: *const Mix) -> usize;
    fn obs_video_mix_reuse_render_space(mix: *const Mix) -> i32;
    fn obs_video_mix_reuse_base_width(mix: *const Mix) -> u32;
    fn obs_video_mix_reuse_base_height(mix: *const Mix) -> u32;
    fn obs_video_mix_reuse_rendered(mix: *const Mix) -> bool;
}

struct Seam;

impl crate::video_mix_reuse::Host for Seam {
    type Mix = *const Mix;

    fn mix_count(&mut self) -> usize {
        // SAFETY: the core is initialized and its mix list is not changing.
        unsafe { obs_video_mix_reuse_count() }
    }

    fn mix_at(&mut self, index: usize) -> Self::Mix {
        // SAFETY: `index < mix_count()` in the same live mix list.
        unsafe { obs_video_mix_reuse_at(index) }
    }

    fn view(&mut self, mix: Self::Mix) -> usize {
        // SAFETY: a listed mix is live.
        unsafe { obs_video_mix_reuse_view(mix) }
    }

    fn render_space(&mut self, mix: Self::Mix) -> i32 {
        // SAFETY: as in `view`.
        unsafe { obs_video_mix_reuse_render_space(mix) }
    }

    fn base_width(&mut self, mix: Self::Mix) -> u32 {
        // SAFETY: as in `view`.
        unsafe { obs_video_mix_reuse_base_width(mix) }
    }

    fn base_height(&mut self, mix: Self::Mix) -> u32 {
        // SAFETY: as in `view`.
        unsafe { obs_video_mix_reuse_base_height(mix) }
    }

    fn rendered(&mut self, mix: Self::Mix) -> bool {
        // SAFETY: as in `view`; the adapter loads the flag atomically, as the
        // original did.
        unsafe { obs_video_mix_reuse_rendered(mix) }
    }
}

/// `bool obs_video_can_reuse_mix_texture(const struct obs_core_video_mix *mix,
/// size_t *idx)`: find the first earlier listed mix whose rendered texture
/// `mix` can reuse and store its listed index in `*idx`, leaving `*idx`
/// untouched when there is none.
///
/// # Safety
/// As for the C function: the core is initialized, `mix` is live, `idx` is
/// writable, and the mix list does not change during the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_video_can_reuse_mix_texture(mix: *const Mix, idx: *mut usize) -> bool {
    // SAFETY: the caller passes a writable `size_t`; it is written only on a
    // match, as in the C.
    let idx = unsafe { &mut *idx };
    crate::video_mix_reuse::can_reuse_mix_texture(&mut Seam, mix, idx)
}
