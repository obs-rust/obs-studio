include_guard(DIRECTORY)

find_package(MbedTLS 3...<4 REQUIRED)
find_package(nlohmann_json 3.11 REQUIRED)

if(NOT TARGET OBS::blake2)
  add_subdirectory("${CMAKE_SOURCE_DIR}/deps/blake2" "${CMAKE_BINARY_DIR}/deps/blake2")
endif()

target_link_libraries(obs-studio PRIVATE MbedTLS::mbedtls nlohmann_json::nlohmann_json OBS::blake2)

obs_frontend_add_sources(LINUX_UPDATE)
