cmake_minimum_required(VERSION 3.28...3.30)

add_library(win-asio MODULE)
add_library(OBS::asio ALIAS win-asio)
set(MODULE_DESCRIPTION "OBS ASIO module")

target_sources(
  win-asio
  PRIVATE
    asio-callbacks.h
    asio-common.h
    asio-compat.h
    asio-device-list.h
    asio-device.h
    asio-format.h
    build/win-asio.windows+.h.c
    iasiodrv.h
    obs-asio-rust.h
    win-asio.h
)

corrosion_import_crate(
  MANIFEST_PATH "${CMAKE_SOURCE_DIR}/Cargo.toml"
  CRATES obs-asio-native
  CRATE_TYPES staticlib
  PROFILE "${OBS_RUST_PROFILE}"
)
obs_serialize_cargo_build(obs-asio)

target_link_libraries(win-asio PRIVATE OBS::libobs OBS::frontend-api obs_asio-static)

configure_file(cmake/windows/obs-module.rc.in win-asio.rc)
target_sources(win-asio PRIVATE win-asio.rc)

set_target_properties_obs(win-asio PROPERTIES FOLDER plugins/win-asio PREFIX "")
