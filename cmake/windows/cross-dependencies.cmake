# Files a Windows build on Linux needs in place of a Visual Studio installation and
# Windows programs (#7840). Each is pinned by SHA-256 and unpacked once.

include_guard(GLOBAL)

if(NOT DEFINED OBS_WINDOWS_CROSS_DIR)
  set(OBS_WINDOWS_CROSS_DIR "${CMAKE_CURRENT_LIST_DIR}/../../.deps/windows-cross")
endif()
cmake_path(NORMAL_PATH OBS_WINDOWS_CROSS_DIR)

# obs_windows_cross_fetch(<out-var> <name> <url> <sha256>): the directory the
# archive is unpacked in. A failed download or another hash stops the configure.
function(
  obs_windows_cross_fetch
  out
  name
  url
  sha256
)
  string(SUBSTRING "${sha256}" 0 12 key)
  set(dir "${OBS_WINDOWS_CROSS_DIR}/${name}-${key}")
  if(NOT EXISTS "${dir}/.sha256")
    message(STATUS "Downloading ${name} for the Windows cross build")
    set(archive "${dir}.download")
    file(DOWNLOAD "${url}" "${archive}" STATUS status TLS_VERIFY ON)
    list(GET status 0 code)
    if(NOT code EQUAL 0)
      file(REMOVE "${archive}")
      message(FATAL_ERROR "Downloading ${name} from ${url} failed: ${status}")
    endif()
    file(SHA256 "${archive}" actual)
    if(NOT actual STREQUAL sha256)
      file(REMOVE "${archive}")
      message(FATAL_ERROR "${name} from ${url} has SHA-256 ${actual}, expected ${sha256}")
    endif()
    file(REMOVE_RECURSE "${dir}")
    file(ARCHIVE_EXTRACT INPUT "${archive}" DESTINATION "${dir}")
    file(REMOVE "${archive}")
    file(WRITE "${dir}/.sha256" "${sha256}")
  endif()
  set(${out} "${dir}" PARENT_SCOPE)
endfunction()

# obs_windows_cross_tools(): programs that run on the Linux host.
function(obs_windows_cross_tools)
  # moc, uic and rcc from the pinned Linux Qt; the Windows Qt has only .exe files.
  if(NOT QT_HOST_PATH)
    set(OBS_SOURCE_ROOT "${CMAKE_SOURCE_DIR}")
    include("${CMAKE_SOURCE_DIR}/cmake/cross/host-qt.cmake")
    _obs_cross_uic(_)
    set(QT_HOST_PATH "${CMAKE_SOURCE_DIR}/.deps/host-${OBS_CROSS_HOST_QT_TAG}" CACHE PATH "Linux Qt for moc, uic and rcc" FORCE)
  endif()

  # The IDL compiler in place of midl.exe. TODO(forge-ci/soldr#5299): ask soldr.
  if(NOT OBS_WIDL)
    obs_windows_cross_fetch(
      widl widl
      "https://media.githubusercontent.com/media/zackees/soldr-toolchain/assets/widl/13.0.0/linux-x64-gnu/bundle.tar.zst"
      42d6add4ff16670b460e26521d1d828bbdbbfff5cfe6d8088870a13df7f20b34
    )
    file(GLOB_RECURSE program LIST_DIRECTORIES FALSE "${widl}/bin/widl" "${widl}/*/bin/widl")
    if(NOT program)
      message(FATAL_ERROR "No widl below ${widl}")
    endif()
    list(GET program 0 program)
    set(OBS_WIDL "${program}" CACHE FILEPATH "IDL compiler (widl) for a Windows cross build" FORCE)
  endif()

  # obs-deps has SWIG as a Windows program only. Stock SWIG 4.2 needs no patch for
  # the stable Python ABI; obspython sets Py_LIMITED_API.
  if(NOT SWIG_EXECUTABLE)
    obs_windows_cross_fetch(
      swig swig
      "https://files.pythonhosted.org/packages/2f/df/11c14b2a71b0d94a226682cee3beaecf7cdb88cc20a4f276f5fc316b93e1/swig-4.2.1-py2.py3-none-manylinux_2_5_x86_64.manylinux1_x86_64.whl"
      c7b2db2ccff556dbfc88ef98773b3524b18bc4077ea1d7a5d7339c3a1f3f70dc
    )
    file(CHMOD "${swig}/swig/data/bin/swig" PERMISSIONS OWNER_READ OWNER_WRITE OWNER_EXECUTE GROUP_READ GROUP_EXECUTE)
    set(SWIG_EXECUTABLE "${swig}/swig/data/bin/swig" CACHE FILEPATH "SWIG that runs on the build host" FORCE)
    set(SWIG_DIR "${swig}/swig/data/share/swig/4.2.1" CACHE PATH "SWIG library directory" FORCE)
  endif()
endfunction()
