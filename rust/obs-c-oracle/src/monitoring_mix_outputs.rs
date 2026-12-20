//! `oracle_*` build of
//! `libobs/audio-monitoring/monitoring-mix-outputs.c.h`
//! (oracle/monitoring_mix_outputs.c).
//!
//! The handle is the C's opaque `struct obs_monitoring_mix_outputs`; the
//! audio is passed through as an opaque `struct audio_data *`.

use core::ffi::c_void;

/// `obs_monitoring_mix_output_fn`.
pub type OracleOutputFn = unsafe extern "C" fn(param: *mut c_void, frames: *mut c_void);

unsafe extern "C" {
    pub fn oracle_monitoring_mix_outputs_create() -> *mut c_void;
    pub fn oracle_monitoring_mix_outputs_destroy(outputs: *mut c_void);
    pub fn oracle_monitoring_mix_outputs_connect(
        outputs: *mut c_void,
        callback: Option<OracleOutputFn>,
        param: *mut c_void,
    ) -> bool;
    pub fn oracle_monitoring_mix_outputs_disconnect(
        outputs: *mut c_void,
        callback: Option<OracleOutputFn>,
        param: *mut c_void,
    );
    pub fn oracle_monitoring_mix_outputs_dispatch(outputs: *mut c_void, audio: *mut c_void);
}
