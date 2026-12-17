//! `obs-studio-rust`: control OBS streaming and bridge MCP clients from the command line.

#![forbid(unsafe_code)]

use std::process::ExitCode;

fn main() -> ExitCode {
    obs_studio_rust::cli::run_from_env()
}
