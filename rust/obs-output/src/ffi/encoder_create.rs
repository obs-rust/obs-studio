//! `obs_video_encoder_create()` and `obs_audio_encoder_create()` (public,
//! #6612) over the live adapter `libobs/obs-encoder-create-fields.c.h`,
//! which keeps the type lookup, the allocation, the info copies, the shared
//! init, the logs, the module lookup, the serial, the control block, the
//! list and the failure path's destroy in C.
use crate::encoder_create::{Create, Kind, admitted, create};
use ::core::ffi::{c_char, c_void};
use ::core::ptr;

unsafe extern "C" {
    fn obs_encoder_create_entry_find(id: *const c_char) -> *const c_void;
    fn obs_encoder_create_entry_info_type(info: *const c_void) -> i32;
    fn obs_encoder_create_entry_info_caps(info: *const c_void) -> u32;
    fn obs_encoder_create_entry_alloc(mixer_idx: usize) -> *mut c_void;
    fn obs_encoder_create_entry_log_not_found(id: *const c_char);
    fn obs_encoder_create_entry_own_id(encoder: *mut c_void, id: *const c_char, encoder_type: i32);
    fn obs_encoder_create_entry_copy_info(encoder: *mut c_void, info: *const c_void);
    fn obs_encoder_create_entry_init(
        encoder: *mut c_void,
        name: *const c_char,
        settings: *mut c_void,
        hotkey_data: *mut c_void,
    ) -> bool;
    fn obs_encoder_create_entry_log_create_failed(name: *const c_char, id: *const c_char);
    fn obs_encoder_create_entry_destroy(encoder: *mut c_void);
    fn obs_encoder_create_entry_set_owner(encoder: *mut c_void, info: *const c_void);
    fn obs_encoder_create_entry_assign_serial(encoder: *mut c_void);
    fn obs_encoder_create_entry_init_control(encoder: *mut c_void);
    fn obs_encoder_create_entry_insert(encoder: *mut c_void);
    fn obs_encoder_create_entry_set_frame_rate_divisor(encoder: *mut c_void);
    fn obs_encoder_create_entry_log_created(name: *const c_char, id: *const c_char);
    fn obs_encoder_create_entry_log_deprecated(id: *const c_char);
}

/// The caller's arguments, the type the lookup found and the encoder being
/// built.
struct Live {
    id: *const c_char,
    name: *const c_char,
    settings: *mut c_void,
    hotkey_data: *mut c_void,
    info: *const c_void,
    encoder: *mut c_void,
}

// SAFETY (every method below): the constructors admit only a non-NULL id
// and name, and the core calls `find_info()` first, then `alloc()` before
// any entry that takes the encoder, so those get the live encoder
// `bzalloc()` returned (which aborts rather than return NULL); none runs
// after `destroy()`, after which the core returns. The info entries run
// only when `find_info()` found the type, so `info` is its registered,
// never-freed `obs_encoder_info`. The id, name, settings and hotkey data
// are the caller's, passed on exactly as the C passes them.
impl Create for Live {
    fn find_info(&mut self) -> bool {
        // SAFETY: see the impl; find_encoder() takes the caller's id.
        self.info = unsafe { obs_encoder_create_entry_find(self.id) };
        !self.info.is_null()
    }
    fn info_type(&mut self) -> i32 {
        // SAFETY: see the impl; only for a registered type.
        unsafe { obs_encoder_create_entry_info_type(self.info) }
    }
    fn alloc(&mut self, mixer_idx: usize) {
        // SAFETY: allocates and stores the mixer index only.
        self.encoder = unsafe { obs_encoder_create_entry_alloc(mixer_idx) };
    }
    fn log_not_found(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_create_entry_log_not_found(self.id) }
    }
    fn own_id(&mut self, encoder_type: i32) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_create_entry_own_id(self.encoder, self.id, encoder_type) }
    }
    fn copy_info(&mut self) {
        // SAFETY: see the impl; only for a registered type.
        unsafe { obs_encoder_create_entry_copy_info(self.encoder, self.info) }
    }
    fn init(&mut self) -> bool {
        // SAFETY: see the impl.
        unsafe {
            obs_encoder_create_entry_init(self.encoder, self.name, self.settings, self.hotkey_data)
        }
    }
    fn log_create_failed(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_create_entry_log_create_failed(self.name, self.id) }
    }
    fn destroy(&mut self) {
        // SAFETY: see the impl; the core returns NULL right after, so the
        // pointer is never used again.
        unsafe { obs_encoder_create_entry_destroy(self.encoder) }
    }
    fn set_owner(&mut self) {
        // SAFETY: see the impl; only for a registered type.
        unsafe { obs_encoder_create_entry_set_owner(self.encoder, self.info) }
    }
    fn assign_serial(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_create_entry_assign_serial(self.encoder) }
    }
    fn init_control(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_create_entry_init_control(self.encoder) }
    }
    fn insert(&mut self) {
        // SAFETY: see the impl; init() made the context and the core
        // inserts the encoder once.
        unsafe { obs_encoder_create_entry_insert(self.encoder) }
    }
    fn set_frame_rate_divisor(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_create_entry_set_frame_rate_divisor(self.encoder) }
    }
    fn log_created(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_create_entry_log_created(self.name, self.id) }
    }
    fn info_caps(&mut self) -> u32 {
        // SAFETY: see the impl; only for a registered type.
        unsafe { obs_encoder_create_entry_info_caps(self.info) }
    }
    fn log_deprecated(&mut self) {
        // SAFETY: see the impl.
        unsafe { obs_encoder_create_entry_log_deprecated(self.id) }
    }
}

/// The shared path of both constructors.
fn construct(
    kind: Kind,
    id: *const c_char,
    name: *const c_char,
    settings: *mut c_void,
    hotkey_data: *mut c_void,
) -> *mut c_void {
    if !admitted(!id.is_null(), !name.is_null()) {
        return ptr::null_mut();
    }
    let mut live = Live {
        id,
        name,
        settings,
        hotkey_data,
        info: ptr::null(),
        encoder: ptr::null_mut(),
    };
    if create(&mut live, kind) {
        live.encoder
    } else {
        ptr::null_mut()
    }
}

/// `obs_encoder_t *obs_video_encoder_create(const char *id, const char
/// *name, obs_data_t *settings, obs_data_t *hotkey_data)`.
///
/// # Safety
/// The arguments are what the C requires: an id and name that are NULL or
/// valid for the call, and settings and hotkey data that are NULL or live.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_video_encoder_create(
    id: *const c_char,
    name: *const c_char,
    settings: *mut c_void,
    hotkey_data: *mut c_void,
) -> *mut c_void {
    construct(Kind::Video, id, name, settings, hotkey_data)
}

/// `obs_encoder_t *obs_audio_encoder_create(const char *id, const char
/// *name, obs_data_t *settings, size_t mixer_idx, obs_data_t
/// *hotkey_data)`.
///
/// # Safety
/// As [`obs_video_encoder_create`]; any mixer index is stored as given.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_audio_encoder_create(
    id: *const c_char,
    name: *const c_char,
    settings: *mut c_void,
    mixer_idx: usize,
    hotkey_data: *mut c_void,
) -> *mut c_void {
    construct(Kind::Audio(mixer_idx), id, name, settings, hotkey_data)
}
