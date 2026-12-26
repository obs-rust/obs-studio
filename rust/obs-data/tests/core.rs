//! Shared category test executable.

#[path = "../../obs-asio/tests/asio/main.rs"]
mod asio;
#[path = "../../obs-audio-controls/tests/audio_controls/main.rs"]
mod audio_controls;
#[path = "../../obs-audio-monitoring/tests/audio_monitoring/main.rs"]
mod audio_monitoring;
#[path = "../../obs-callback/tests/callback/main.rs"]
mod callback;
#[path = "data/main.rs"]
mod data;
#[path = "../../obs-encoder/tests/encoder/main.rs"]
mod encoder;
#[path = "../../obs-filters/tests/filters/main.rs"]
mod filters;
#[path = "../../obs-happy-eyeballs/tests/happy_eyeballs/main.rs"]
mod happy_eyeballs;
#[path = "../../obs-hotkey/tests/hotkey/main.rs"]
mod hotkey;
#[path = "../../obs-linux-pipewire/tests/linux_pipewire/main.rs"]
mod linux_pipewire;
#[path = "../../obs-mcp/tests/mcp/main.rs"]
mod mcp;
#[path = "../../obs-media-playback/tests/media_playback/main.rs"]
mod media_playback;
#[path = "../../obs-missing-files/tests/missing_files/main.rs"]
mod missing_files;
#[path = "../../obs-mux-helper/tests/mux_helper/main.rs"]
mod mux_helper;
#[path = "../../obs-mux-protocol/tests/mux_protocol/main.rs"]
mod mux_protocol;
#[path = "../../obs-mux-writer/tests/mux_writer/main.rs"]
mod mux_writer;
#[path = "../../obs-core/tests/obs_core/main.rs"]
mod obs_core;
#[path = "../../obs-output/tests/output/main.rs"]
mod output;
#[path = "../../obs-outputs/tests/outputs/main.rs"]
mod outputs;
#[path = "../../obs-properties/tests/properties/main.rs"]
mod properties;
#[path = "../../obs-scene/tests/scene/main.rs"]
mod scene;
#[path = "../../obs-source/tests/source/main.rs"]
mod source;
#[path = "../../obs-source-seam/tests/source_seam/main.rs"]
mod source_seam;
