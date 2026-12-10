//! obs-graphics integration tests: shader (one module per former tests/*.rs file, #968).

mod effect_destroy;
mod effect_destroy_parity;
mod effect_file;
mod effect_file_parity;
mod effect_lookups;
mod effect_lookups_layout;
mod effect_lookups_parity;
mod effect_param_numbers;
mod effect_param_numbers_parity;
mod effect_param_types;
mod effect_param_types_parity;
mod effect_params;
mod effect_params_parity;
mod effect_parser;
mod effect_parser_compile;
mod effect_parser_compile_parity;
mod effect_parser_entry;
mod effect_parser_entry_parity;
mod effect_parser_funcs;
mod effect_parser_funcs_parity;
mod effect_parser_lifecycle;
mod effect_parser_params;
mod effect_parser_params_parity;
mod effect_parser_parity;
mod effect_parser_passes;
mod effect_parser_passes_parity;
mod effect_parser_writer;
mod effect_parser_writer_parity;
mod effect_passes;
mod effect_passes_parity;
mod linear_srgb;
mod linear_srgb_parity;
mod shader_file;
mod shader_file_parity;
mod shader_param_introspection;
mod shader_param_introspection_parity;
mod shader_param_names;
mod shader_param_names_parity;
mod shader_param_values;
mod shader_param_values_parity;


mod shader_parse;
mod shader_parse_parity;
mod shader_params;
mod shader_params_parity;
mod shader_parser;
mod shader_parser_parity;

mod effect_parser_lifecycle_parity;

mod shader_sampler_convert;

mod shader_sampler_convert_parity;

use std::sync::Mutex;

/// Held by every test here that swaps the process-wide log handler
/// (`base_set_log_handler`) or uses the effect pass device stand-in, so two
/// tests never interleave their save and restore.
pub(crate) static LOG_HANDLER: Mutex<()> = Mutex::new(());

mod stagesurface_getters;
mod stagesurface_getters_parity;
mod stencil;
mod stencil_parity;
