//! Source profiler runs over libobs's global procs (#5944, #5939).
use super::ObsBackend;
use crate::server::ToolError;
use crate::tools::EmptyInput;
use crate::tools::profiler::{
    ProfilerBackend, ProfilerResults, ProfilerStartInput, ProfilerStatus, parse_results,
    parse_status,
};

fn missing() -> ToolError {
    ToolError::not_ready("libobs has no source profiler run procs (#5939)")
}

impl ProfilerBackend for ObsBackend {
    fn profiler_start(&self, request: ProfilerStartInput) -> Result<ProfilerStatus, ToolError> {
        if crate::tools::waiting::WaitBackend::cancelled(self) {
            return Err(ToolError::not_ready("OBS control is shutting down"));
        }
        let started =
            crate::ffi::profiler_run_start(request.gpu, request.seconds).ok_or_else(missing)?;
        if !started {
            return Err(ToolError::not_ready(
                "a timed source profiler run needs a frame rate: video is not initialized",
            ));
        }
        self.profiler_status(EmptyInput {})
    }
    fn profiler_stop(&self, request: EmptyInput) -> Result<ProfilerStatus, ToolError> {
        if !crate::ffi::profiler_run_stop() {
            return Err(missing());
        }
        self.profiler_status(request)
    }
    fn profiler_status(&self, _: EmptyInput) -> Result<ProfilerStatus, ToolError> {
        parse_status(
            &crate::ffi::profiler_run_json(c"source_profiler_run_status").ok_or_else(missing)?,
        )
    }
    fn profiler_results(&self, _: EmptyInput) -> Result<ProfilerResults, ToolError> {
        parse_results(
            &crate::ffi::profiler_run_json(c"source_profiler_run_results").ok_or_else(missing)?,
        )
    }
}
