//! `oracle_*` build of `shared/media-playback/media-playback/frame-build.c.h`
//! (oracle/media_frame_build.c), the original C frame build of the media. It
//! calls the host table it is given and the original C clock and frame
//! description, so a test passes it the same table as the Rust build
//! (`obs-media-playback`'s `MpBuildAudioHost` and `MpBuildVideoHost`, whose
//! layout [`oracle_mp_frame_build_layout`] checks).

use core::ffi::c_void;

unsafe extern "C" {
    /// `mp_frame_build_audio()`. `host` points to a `struct
    /// mp_build_audio_host` whose function pointers are all set.
    pub fn oracle_mp_frame_build_audio(host: *const c_void);
    /// `mp_frame_build_video()`. `host` points to a `struct
    /// mp_build_video_host` whose function pointers are all set.
    pub fn oracle_mp_frame_build_video(host: *const c_void, preload: bool);
    /// `mp_frame_build_planes()`. `src` points to a `struct
    /// mp_build_src_planes`; `out` receives the `struct mp_build_planes`.
    pub fn oracle_mp_frame_build_planes_into(
        src: *const c_void,
        count: usize,
        height: i32,
        out: *mut c_void,
    );
    /// The sizes and field offsets of `frame-build.h`'s structs, as the C
    /// compiler lays them out (see oracle/media_frame_build.c).
    pub fn oracle_mp_frame_build_layout(out: *mut [usize; FRAME_BUILD_LAYOUT_LEN]);
}

/// The length of [`oracle_mp_frame_build_layout`]'s array.
pub const FRAME_BUILD_LAYOUT_LEN: usize = 93;
