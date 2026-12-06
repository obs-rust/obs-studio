//! `obs_output_set_service()` (`EXPORT`, #6210) over the live adapter
//! `libobs/obs-output-set-service-fields.c.h`, which keeps every field, the
//! NULL check and its diagnostic and the flag check and its warning in C.
use crate::output_set_service::{Output, set_service};
use ::core::ffi::{CStr, c_char, c_void};
use ::core::ptr::NonNull;

unsafe extern "C" {
    fn obs_output_set_service_valid(output: *const c_void, func: *const c_char) -> bool;
    fn obs_output_set_service_flag(output: *const c_void, func: *const c_char) -> bool;
    fn obs_output_set_service_active(output: *const c_void) -> bool;
    fn obs_output_set_service_service_active(service: *const c_void) -> bool;
    fn obs_output_set_service_former(service: *const c_void) -> *mut c_void;
    fn obs_output_set_service_detach(former: *mut c_void);
    fn obs_output_set_service_store(output: *mut c_void, service: *mut c_void);
    fn obs_output_set_service_link(service: *mut c_void, output: *mut c_void);
}

/// An `obs_service_t *`, never NULL.
#[derive(Clone, Copy)]
pub struct Service(NonNull<c_void>);

/// An `obs_output_t *`, never NULL: a service's former output.
#[derive(Clone, Copy)]
pub struct Former(NonNull<c_void>);

/// The caller's output; NULL only before [`Output::valid`] refuses it.
struct Live(*mut c_void);

impl Output for Live {
    type Service = Service;
    type Former = Former;

    fn valid(&mut self, func: &'static CStr) -> bool {
        // SAFETY: the adapter only compares the pointer with NULL and logs.
        unsafe { obs_output_set_service_valid(self.0, func.as_ptr()) }
    }
    fn flag_service(&mut self, func: &'static CStr) -> bool {
        // SAFETY: valid() passed, so the output is the caller's live one.
        unsafe { obs_output_set_service_flag(self.0, func.as_ptr()) }
    }
    fn active(&mut self) -> bool {
        // SAFETY: as in flag_service(); the adapter loads the atomic flag.
        unsafe { obs_output_set_service_active(self.0) }
    }
    fn service_active(&mut self, service: Service) -> bool {
        // SAFETY: the caller's non-NULL service is live.
        unsafe { obs_output_set_service_service_active(service.0.as_ptr()) }
    }
    fn former(&mut self, service: Service) -> Option<Former> {
        // SAFETY: as in service_active().
        NonNull::new(unsafe { obs_output_set_service_former(service.0.as_ptr()) }).map(Former)
    }
    fn detach(&mut self, former: Former) {
        // SAFETY: a service's output link names a live output, as the C
        // assumes.
        unsafe { obs_output_set_service_detach(former.0.as_ptr()) }
    }
    fn store_service(&mut self, service: Service) {
        // SAFETY: as in flag_service() and service_active().
        unsafe { obs_output_set_service_store(self.0, service.0.as_ptr()) }
    }
    fn link_service(&mut self, service: Service) {
        // SAFETY: as in store_service().
        unsafe { obs_output_set_service_link(service.0.as_ptr(), self.0) }
    }
}

/// `void obs_output_set_service(obs_output_t *output,
/// obs_service_t *service)`.
///
/// # Safety
/// A non-NULL output is live, as the C requires; a non-NULL service is live
/// and its output link, if any, names a live output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn obs_output_set_service(output: *mut c_void, service: *mut c_void) {
    set_service(&mut Live(output), NonNull::new(service).map(Service));
}
