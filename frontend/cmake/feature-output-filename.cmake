include_guard(DIRECTORY)

# The recording, replay buffer, screenshot and stream-dump file names
# (obs-rust/obs-studio#6114). The decisions are rust/obs-output-filename,
# linked into the frontend through the frontend's staticlib rust/obs-frontend
# (frontend-rust.cmake). With the frontend's Rust the two headers are all the
# frontend compiles; without it (the OBS_LIBOBS_BACKEND=C rollback build, or
# cargo missing) the C units stay in the frontend, as upstream OBS does.
if(TARGET obs_frontend-static)
  obs_frontend_add_sources(OUTPUT_FILENAME_RUST_HEADER)
else()
  obs_frontend_add_sources(OUTPUT_FILENAME_REFERENCE)
endif()
