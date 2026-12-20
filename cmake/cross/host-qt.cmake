include_guard(GLOBAL)
include(${CMAKE_CURRENT_LIST_DIR}/release-download.cmake)
set(OBS_CROSS_HOST_QT_TAG qt6-6.11.1)
set(OBS_CROSS_HOST_QT_ASSET qt6-6.11.1-linux-x86_64-glibc2.28-release-testlib.tar.zst)
set(OBS_CROSS_HOST_QT_SHA256 021cb3b0f3890851a6787c127f2b94ad0da7c5a20bc3402f09a76656c277dc6e)
function(_obs_cross_uic out)
  set(dir "${OBS_SOURCE_ROOT}/.deps/host-${OBS_CROSS_HOST_QT_TAG}")
  if(NOT EXISTS "${dir}/.sha256")
    set(archive "${OBS_SOURCE_ROOT}/.deps/${OBS_CROSS_HOST_QT_ASSET}")
    obs_cross_release_download(
      "host Qt for uic"
      obs-rust/obs-studio-libs
      ${OBS_CROSS_HOST_QT_TAG}
      ${OBS_CROSS_HOST_QT_ASSET}
      "${archive}"
      ${OBS_CROSS_HOST_QT_SHA256}
    )
    file(REMOVE_RECURSE "${dir}")
    file(ARCHIVE_EXTRACT INPUT "${archive}" DESTINATION "${dir}")
    file(REMOVE "${archive}")
    file(WRITE "${dir}/.sha256" "${OBS_CROSS_HOST_QT_SHA256}")
  endif()
  file(GLOB_RECURSE uic LIST_DIRECTORIES FALSE "${dir}/*/uic" "${dir}/uic")
  list(FILTER uic INCLUDE REGEX "/(bin|libexec)/uic$")
  if(NOT uic)
    message(FATAL_ERROR "No uic under ${dir}")
  endif()
  list(GET uic 0 uic)
  set(${out} "${uic}" PARENT_SCOPE)
endfunction()
