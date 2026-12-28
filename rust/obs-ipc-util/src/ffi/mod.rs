//! The C ABI of `shared/ipc-util/ipc-util/pipe.h`'s server half:
//! `ipc_pipe_server_start()` and `ipc_pipe_server_free()`, which the hybrid
//! `plugins/win-capture` links in place of the original C. Windows only, as
//! the C server is; the client functions stay C.

cfg_select! {
    windows => {
        mod windows;
        pub use windows::{
            IpcPipeServer, ReadCallback, ipc_pipe_server_free, ipc_pipe_server_start,
        };
    }
    _ => {}
}
