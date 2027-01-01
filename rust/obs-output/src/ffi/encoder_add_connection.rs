//! The hidden `add_connection()` (#6307) over the live adapter
//! `libobs/obs-encoder-add-connection-fields.c.h`, which keeps the type, the
//! audio and video info, the media calls with `receive_audio()` and
//! `receive_video()`, `gpu_encode_available()` and `start_gpu_encode()`, the
//! group mutex and fields and `add_ready_encoder_group()` in C. The state
//! flags go through their owner ([`EncoderState`], #7706). The one struct crossing is the public `struct video_scale_info`,
//! which C fills and C reads back.
use crate::encoder_add_connection::{Encoder, add_connection as core};
use crate::ffi::encoder_audio_getters::AudioFields;
use crate::ffi::encoder_receive_audio::receive_audio;
use ::core::ffi::{c_int, c_void};
use ::core::ptr;
use ::core::ptr::NonNull;
use obs_core::ffi::encoder_audio_format::EncoderAudioFormat;
use obs_core::ffi::encoder_group::{EncoderGroup, group_of};
use obs_core::ffi::encoder_media::EncoderMedia;
use obs_core::ffi::encoder_state::EncoderState;
use obs_core::ffi::encoder_timebase::EncoderTimebase;
use obs_media_io::ffi::audio_io::{audio_data, audio_output_callback_t};
use obs_media_io::ffi::audio_output::AudioOutput;
use obs_media_io::ffi::video_io::video_scale_info;

unsafe extern "C" {
    fn obs_encoder_add_connection_entry_type(encoder: *const c_void) -> c_int;
    fn obs_encoder_add_connection_entry_connect_audio(encoder: *mut c_void, audio: *mut c_void);
    fn obs_encoder_add_connection_entry_video_info(
        encoder: *mut c_void,
        info: *mut video_scale_info,
    );
    fn obs_encoder_add_connection_entry_gpu_encode(encoder: *const c_void) -> bool;
    fn obs_encoder_add_connection_entry_start_gpu_encode(encoder: *mut c_void);
    fn obs_encoder_add_connection_entry_start_raw_video(
        encoder: *mut c_void,
        video: *mut c_void,
        info: *const video_scale_info,
        divisor: u32,
    );
    fn obs_encoder_add_connection_entry_add_ready_group(encoder: *mut c_void);
    fn obs_encoder_audio_getters_fields(encoder: *const c_void) -> AudioFields;
    fn obs_get_audio() -> *mut c_void;
}

/// `receive_audio` typed as `audio_output_callback_t` for callback-identity
/// checks against `AudioOutput`'s mix registry.
fn receive_audio_callback() -> audio_output_callback_t {
    // SAFETY: `crate::ffi::encoder_receive_audio::AudioData` and
    // `obs_media_io::ffi::audio_io::audio_data` have identical `#[repr(C)]`
    // layouts (`struct audio_data`).
    let f: unsafe extern "C" fn(*mut c_void, usize, *mut audio_data) =
        unsafe { ::core::mem::transmute(receive_audio as *const ()) };
    Some(f)
}

/// The caller's encoder, the video info `video_info()` filled (zeroed
/// before, as the original's `= {0}`), and the group `load_group()` read.
struct Live {
    encoder: *mut c_void,
    info: video_scale_info,
    group: *mut c_void,
    /// The group's members, while the core holds its mutex.
    members: Option<EncoderGroup>,
}

impl Live {
    /// The output that the encoder is bound to.
    fn media_owner(&self) -> EncoderMedia {
        // SAFETY: the live encoder of the impl below, which is never NULL.
        unsafe { EncoderMedia::of(NonNull::new_unchecked(self.encoder)) }
    }

    /// The encoder's state flags.
    fn state(&self) -> EncoderState {
        // SAFETY: the live encoder of the impl below, which is never NULL.
        unsafe { EncoderState::of(NonNull::new_unchecked(self.encoder)) }
    }

    /// The encoder's timebase and frame rate divisor.
    fn timebase(&self) -> EncoderTimebase {
        // SAFETY: the live encoder of the impl below, which is never NULL.
        unsafe { EncoderTimebase::of(NonNull::new_unchecked(self.encoder)) }
    }
}

// SAFETY (every method below): the encoder is the caller's live one, which
// obs_encoder_start() holds under its init mutex for the call. The group
// steps run only after load_group() returned true, on the group it read,
// which holds a strong reference to the encoder and so outlives the call;
// the lock and unlock pair as the core makes them, on this thread. The info
// is this struct's own field, valid for the adapter's write and read.
impl Encoder for Live {
    fn encoder_type(&mut self) -> i32 {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_type(self.encoder) }
    }
    fn connect_audio(&mut self) {
        // SAFETY: see the impl. Attach the async worker *before* connecting to
        // audio-io so the first RT callback can offload immediately. Oracle
        // dummy encoders have planes == 0 / blocksize == 0 and attach nothing.
        // For non-core custom `audio_t` mixes that already have an external
        // (non-encoder) observer callback registered, stay synchronous so
        // reverse-registration observer ordering is preserved.
        unsafe {
            let media = self.media_owner().media();
            let format = EncoderAudioFormat::of(NonNull::new_unchecked(self.encoder));
            let (planes, blocksize) = (format.planes(), format.block_size());
            if planes > 0 && blocksize > 0 {
                let fields = obs_encoder_audio_getters_fields(self.encoder);
                let mixer_idx = fields.mixer_index.as_ref().copied().unwrap_or(0);
                let is_core_audio = !media.is_null() && media == obs_get_audio();
                let has_external_observer = !is_core_audio
                    && !media.is_null()
                    && (&*(media as *const AudioOutput))
                        .mix_has_other_callback(mixer_idx, receive_audio_callback());
                if !has_external_observer {
                    crate::ffi::audio_encoder_worker::attach(self.encoder, planes, blocksize);
                }
            }
            obs_encoder_add_connection_entry_connect_audio(self.encoder, media);
        }
    }
    fn video_info(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_video_info(self.encoder, &mut self.info) }
    }
    fn gpu_encode_available(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_gpu_encode(self.encoder) }
    }
    fn start_gpu_encode(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_start_gpu_encode(self.encoder) }
    }
    fn start_raw_video(&mut self) {
        let divisor = self.timebase().divisor();
        // SAFETY: see the impl.
        unsafe {
            obs_encoder_add_connection_entry_start_raw_video(
                self.encoder,
                self.media_owner().media(),
                &self.info,
                divisor,
            );
        }
    }
    fn load_group(&mut self) -> bool {
        // SAFETY: see the impl.
        let group = NonNull::new(self.encoder).and_then(|encoder| unsafe { group_of(encoder) });
        self.group = group.map_or(ptr::null_mut(), NonNull::as_ptr);
        !self.group.is_null()
    }
    fn lock_group(&mut self) {
        // SAFETY: see the impl; the group outlives the value, which
        // unlock_group() drops.
        self.members = NonNull::new(self.group).map(|group| unsafe { EncoderGroup::lock(group) });
    }
    fn divisors_lcm(&mut self) -> u32 {
        self.members.as_ref().map_or(0, EncoderGroup::divisors_lcm)
    }
    fn set_divisors_lcm(&mut self, lcm: u32) {
        if let Some(group) = &self.members {
            group.set_divisors_lcm(lcm);
        }
    }
    fn frame_rate_divisor(&mut self) -> u32 {
        self.timebase().divisor()
    }
    fn group_started(&mut self) -> u32 {
        self.members.as_ref().map_or(0, EncoderGroup::started)
    }
    fn set_group_started(&mut self, started: u32) {
        if let Some(group) = &self.members {
            group.set_started(started);
        }
    }
    fn group_encoders(&mut self) -> usize {
        self.members.as_ref().map_or(0, EncoderGroup::len)
    }
    fn unlock_group(&mut self) {
        self.members = None;
    }
    fn add_ready_group(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_add_connection_entry_add_ready_group(self.encoder) }
    }
    fn set_active(&mut self) {
        self.state().set_active(true);
    }
}

/// `void add_connection(struct obs_encoder *encoder)`.
///
/// # Safety
/// The encoder is live, as the C requires (`obs_encoder_start()` passes the
/// one it holds).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn add_connection(encoder: *mut c_void) {
    core(&mut Live {
        encoder,
        info: video_scale_info {
            format: 0,
            width: 0,
            height: 0,
            range: 0,
            colorspace: 0,
        },
        group: ptr::null_mut(),
        members: None,
    });
}
