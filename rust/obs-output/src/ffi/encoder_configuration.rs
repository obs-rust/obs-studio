//! C ABI conversion over borrowed encoder fields; caller retains ownership. The
//! scaled size, the scale type, the divisor, the frame rate override and the state
//! flags go through their owners ([`EncoderVideoRequest`], [`EncoderTimebase`],
//! [`EncoderFpsOverride`] and [`EncoderState`], #7706).
use crate::encoder_configuration::{self as core, Configuration, Effects, Request};
use ::core::ffi::{CStr, c_char, c_int, c_void};
use ::core::ptr::NonNull;
use obs_core::ffi::encoder_fps_override::EncoderFpsOverride;
use obs_core::ffi::encoder_media::EncoderMedia;
use obs_core::ffi::encoder_state::EncoderState;
use obs_core::ffi::encoder_timebase::EncoderTimebase;
use obs_core::ffi::encoder_video_request::EncoderVideoRequest;

#[repr(C)]
pub struct Fields {
    pub kind: *const c_int,
    pub name: *const c_char,
}
unsafe extern "C" {
    fn obs_encoder_configuration_fields(encoder: *mut c_void) -> Fields;
    fn obs_encoder_configuration_output_size(media: *mut c_void, w: *mut u32, h: *mut u32) -> bool;
    fn blog(level: c_int, format: *const c_char, ...);
}
/// The caller's encoder, which it holds exclusively.
struct Live {
    fields: Fields,
    request: EncoderVideoRequest,
    timebase: EncoderTimebase,
    fps_override: EncoderFpsOverride,
    state: EncoderState,
    media: EncoderMedia,
}
/// None for a NULL encoder, for which the core only logs.
struct Encoder(Option<Live>);
impl Encoder {
    fn live(&mut self) -> &mut Live {
        self.0.as_mut().expect("validated encoder")
    }
}
impl Effects for Encoder {
    fn log(&mut self, level: i32, format: &'static CStr) {
        let name = self
            .0
            .as_ref()
            .map_or(::core::ptr::null(), |live| live.fields.name);
        // SAFETY: formats are static C strings; name is borrowed for this synchronous call.
        unsafe {
            blog(level, format.as_ptr(), name);
        }
    }
    fn output_size(&mut self) -> Option<(u32, u32)> {
        let media = self.0.as_ref()?.media.media();
        let (mut w, mut h) = (0, 0);
        // SAFETY: adapter accepts NULL media and writes the two local dimensions.
        unsafe { obs_encoder_configuration_output_size(media, &mut w, &mut h) }.then_some((w, h))
    }
    fn scaled_size(&mut self, width: u32, height: u32) {
        self.live().request.set_scaled_size(width, height);
    }
    fn gpu_scale(&mut self, scale: i32) {
        self.live().request.set_gpu_scale_type(scale);
    }
    fn divisor(&mut self, divisor: u32) {
        self.live().timebase.set_divisor(divisor);
    }
    fn free_override(&mut self) {
        self.live().fps_override.free();
    }
    fn create_override(&mut self, divisor: u32) {
        let live = self.live();
        // SAFETY: the encoder's media is a live video output, which outlives the
        // encoder's use of it, as the C requires.
        unsafe { live.fps_override.create(live.media.media(), divisor) };
    }
}
/// # Safety
/// A non-null encoder is live and exclusively held for configuration.
unsafe fn configure(encoder: *mut c_void, request: Request) -> bool {
    // SAFETY: NULL is refused before any C member address is taken. The caller
    // retains the encoder and synchronizes the non-atomic configuration fields.
    let live = NonNull::new(encoder).map(|encoder| unsafe {
        Live {
            fields: obs_encoder_configuration_fields(encoder.as_ptr()),
            request: EncoderVideoRequest::of(encoder),
            timebase: EncoderTimebase::of(encoder),
            fps_override: EncoderFpsOverride::of(encoder),
            state: EncoderState::of(encoder),
            media: EncoderMedia::of(encoder),
        }
    });
    // SAFETY: the address is of a field of the live encoder.
    let state = live.as_ref().map(|live| unsafe {
        Configuration {
            kind: *live.fields.kind,
            active: live.state.active(),
            initialized: live.state.initialized(),
            has_override: live.fps_override.get().is_some(),
            has_media: !live.media.media().is_null(),
        }
    });
    core::configure(state, request, &mut Encoder(live))
}

/// # Safety
/// A non-null encoder is live and exclusively held for configuration.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_set_scaled_size(
    encoder: *mut c_void,
    width: u32,
    height: u32,
) {
    // SAFETY: forwarded caller contract; NULL is handled by configure.
    unsafe {
        configure(encoder, Request::ScaledSize(width, height));
    }
}
/// # Safety
/// A non-null encoder is live and exclusively held for configuration.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_set_gpu_scale_type(encoder: *mut c_void, scale: c_int) {
    // SAFETY: forwarded caller contract; NULL is handled by configure.
    unsafe {
        configure(encoder, Request::GpuScale(scale));
    }
}
/// # Safety
/// A non-null encoder is live and exclusively held for configuration.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_encoder_set_frame_rate_divisor(
    encoder: *mut c_void,
    divisor: u32,
) -> bool {
    // SAFETY: forwarded caller contract; NULL is handled by configure.
    unsafe { configure(encoder, Request::Divisor(divisor)) }
}
