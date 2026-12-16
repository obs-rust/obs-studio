//! C ABI entry point for the CMake-packaged `obs-studio-rust` CLI executable (#7036).

#[unsafe(no_mangle)]
pub extern "C" fn obs_studio_rust_cli_main() -> i32 {
    crate::cli::run_exit_code()
}
