//! The C ABI of `shared/ipc-util/ipc-util/pipe.h`'s server half
//! (`ipc_pipe_server_start()` and `ipc_pipe_server_free()`) and of
//! `plugins/win-capture/inject-helper-start.h`
//! (`obs_gc_start_inject_helper()`), which the hybrid `plugins/win-capture`
//! links in place of the C. Windows only, as the C is; the pipe client
//! functions stay C.

cfg_select! {
    windows => {
        mod windows;
        pub use windows::{
            IpcPipeServer, ReadCallback, ipc_pipe_server_free, ipc_pipe_server_start,
        };
        mod windows_inject;
        pub use windows_inject::obs_gc_start_inject_helper;
    }
    _ => {}
}
