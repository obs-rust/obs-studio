mod destroy;
mod destroy_parity;
mod full_stop;
mod full_stop_parity;
mod get_name;
mod get_name_parity;
mod gpu_rescale_setup;
mod gpu_rescale_setup_parity;
mod initialize;
mod initialize_parity;
mod last_error;
mod last_error_parity;
mod media_getters;
mod media_getters_parity;
mod output_list;
mod output_list_parity;
mod packet_ownership;
mod packet_ownership_parity;
mod refcounts;
mod refcounts_parity;
mod set_group;
mod set_group_parity;
mod shutdown;
mod shutdown_parity;

use std::sync::Mutex;

/// Held by every test here that runs the C oracle, which swaps the process-wide
/// log handler (`base_set_log_handler`), so two runs never interleave their
/// save and restore.
pub(crate) static LOG_HANDLER: Mutex<()> = Mutex::new(());

pub(crate) use super::output::isolated;
mod encoder_module;
mod encoder_module_parity;
mod type_info;
mod type_info_parity;
mod video_tex_active;
mod video_tex_active_parity;
mod weak_refs;
mod weak_refs_parity;
