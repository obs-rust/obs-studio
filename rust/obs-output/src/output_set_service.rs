//! `obs_output_set_service()` (`libobs/obs-output-set-service.c.h`, #6210).
//!
//! It refuses, in this order: a NULL output (the `obs_output_valid()`
//! diagnostic), an output without the service flag (the `log_flag_service`
//! warning, which logs as it tests), an active output, a NULL service and an
//! active service, each after the one before passed and without a log of its
//! own. Otherwise the service's former output, if any, loses its service,
//! then the output takes the service and the service takes the output.
//!
//! Replacing an output's service leaves the former service's reverse link
//! to the output in place, as in C (characterized by `test_output_set_service`).
//!
//! Every read and write of the output and the services goes through
//! [`Output`], in the original's order, so the private layout stays in C.
use core::ffi::CStr;

/// `obs_output_set_service`: the name its checks log.
pub const SET_SERVICE: &CStr = c"obs_output_set_service";

/// One output, as `obs_output_set_service()` sees it.
pub trait Output {
    /// A service (`obs_service_t *`), never NULL.
    type Service: Copy;
    /// Another output (`obs_output_t *`), never NULL: a service's former
    /// output, which may be this one.
    type Former: Copy;

    /// `obs_output_valid(output, func)`: false, after its debug log, for a
    /// NULL output.
    fn valid(&mut self, func: &'static CStr) -> bool;
    /// `log_flag_service(output, func)`: the output has the service flag,
    /// else a warning.
    fn flag_service(&mut self, func: &'static CStr) -> bool;
    /// `active(output)`.
    fn active(&mut self) -> bool;
    /// `service->active`.
    fn service_active(&mut self, service: Self::Service) -> bool;
    /// `service->output`.
    fn former(&mut self, service: Self::Service) -> Option<Self::Former>;
    /// `former->service = NULL`.
    fn detach(&mut self, former: Self::Former);
    /// `output->service = service`.
    fn store_service(&mut self, service: Self::Service);
    /// `service->output = output`.
    fn link_service(&mut self, service: Self::Service);
}

/// `obs_output_set_service(output, service)`.
pub fn set_service<O: Output>(output: &mut O, service: Option<O::Service>) {
    if !output.valid(SET_SERVICE) {
        return;
    }
    if !output.flag_service(SET_SERVICE) || output.active() {
        return;
    }
    let Some(service) = service else {
        return;
    };
    if output.service_active(service) {
        return;
    }

    if let Some(former) = output.former(service) {
        output.detach(former);
    }

    output.store_service(service);
    output.link_service(service);
}
