//! obs-media-io integration tests: video (one module per former tests/*.rs file, #968).

pub(crate) mod alloc_count;
mod format_conversion;
mod format_conversion_blocks;
mod format_conversion_decompress_rows;
mod format_conversion_parity;
mod video_fourcc;
mod video_fourcc_layout;
mod video_fourcc_parity;
mod video_frame;
mod video_frame_layout;
mod video_frame_parity;
mod video_io;
mod video_io_inlines;
mod video_io_inlines_layout;
mod video_io_inlines_parity;
mod video_io_parity;
mod video_matrices;
mod video_matrices_layout;
mod video_matrices_parity;
mod video_scaler_plan;
mod video_scaler_plan_parity;
