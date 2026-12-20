# OBS CMake Linux CPack configuration module

include_guard(GLOBAL)

include(cpackconfig_common)

# The obs-rust brand ships its Linux packages under its own name (#3234 moved
# this from cpackconfig_common).
if(OBS_BRAND_RUST)
  set(CPACK_PACKAGE_NAME obs-studio-rust)
endif()

# Add GPLv2 license file to CPack
set(CPACK_RESOURCE_FILE_LICENSE "${CMAKE_SOURCE_DIR}/frontend/data/license/gplv2.txt")
set(CPACK_PACKAGE_EXECUTABLES "${OBS_UNIX_GUI_NAME}")

if(ENABLE_RELEASE_BUILD)
  set(CPACK_PACKAGE_VERSION "${OBS_VERSION_CANONICAL}")
else()
  set(CPACK_PACKAGE_VERSION "${OBS_VERSION}")
endif()

set(CPACK_SOURCE_PACKAGE_FILE_NAME "obs-studio-${CPACK_PACKAGE_VERSION}-sources")
set(CPACK_SOURCE_GENERATOR "TGZ")
set(
  CPACK_SOURCE_IGNORE_FILES
  "/.git"
  "${CMAKE_BINARY_DIR}"
  "/.ccache"
  "/.zccache"
  "/.deps"
)
set(CPACK_ARCHIVE_THREADS 0)

if(OS_LINUX)
  if(NOT CPACK_GENERATOR)
    set(CPACK_GENERATOR "DEB")
  endif()
  set(CPACK_DEBIAN_PACKAGE_SHLIBDEPS TRUE)
  if(OBS_BRAND_RUST)
    # dpkg-shlibdeps runs from the package staging directory. Imported plugins
    # such as obs-browser do not have a relative RPATH to our private libraries.
    set(CPACK_DEBIAN_PACKAGE_SHLIBDEPS_PRIVATE_DIRS ".${CMAKE_INSTALL_PREFIX}/${OBS_LIBRARY_DESTINATION}")
  endif()
  set(CPACK_SET_DESTDIR TRUE)
  set(CPACK_DEBIAN_DEBUGINFO_PACKAGE TRUE)
  set(CPACK_DEBIAN_PACKAGE_MAINTAINER "${OBS_COMPANY_NAME}")
  if(OBS_BRAND_RUST)
    # Started at run time, so shlibdeps can't find them (#2301): xdg-open for
    # Show Recordings and links, portals for Wayland capture.
    set(
      CPACK_DEBIAN_PACKAGE_RECOMMENDS
      "xdg-utils, xdg-desktop-portal, xdg-desktop-portal-gtk | xdg-desktop-portal-backend"
    )
    set(CPACK_DEBIAN_PACKAGE_SUGGESTS "v4l2loopback-dkms")
    set(CPACK_DEBIAN_PACKAGE_MAINTAINER "${OBS_PROJECT_DEVELOPER_NAME}")
    set(CPACK_DEBIAN_PACKAGE_HOMEPAGE "${OBS_PROJECT_HOMEPAGE}")
  endif()
  if(OBS_BRAND_RUST AND OBS_RUST_RELEASE_VERSION)
    include(deb-version)
    obs_deb_version(CPACK_DEBIAN_PACKAGE_VERSION CPACK_DEBIAN_PACKAGE_EPOCH)
  endif()

  # RPM packaging for Fedora and RHEL-family distributions (`cpack -G RPM` or
  # the `fedora` CMake preset).
  set(CPACK_RPM_PACKAGE_LICENSE "GPL-2.0-or-later")
  set(CPACK_RPM_PACKAGE_GROUP "Applications/Multimedia")
  set(CPACK_RPM_PACKAGE_RELEASE 1)
  set(CPACK_RPM_PACKAGE_RELEASE_DIST ON)
  set(CPACK_RPM_PACKAGE_AUTOREQ ON)
  set(CPACK_RPM_FILE_NAME RPM-DEFAULT)
  # Do not claim standard system directories owned by Fedora's filesystem and
  # hicolor-icon-theme packages, which would otherwise conflict at dnf install.
  set(
    CPACK_RPM_EXCLUDE_FROM_AUTO_FILELIST_ADDITION
    /usr/bin
    /usr/include
    /usr/lib
    /usr/lib64
    /usr/share/applications
    /usr/share/icons
    /usr/share/icons/hicolor
    /usr/share/icons/hicolor/256x256
    /usr/share/icons/hicolor/256x256/apps
    /usr/share/icons/hicolor/512x512
    /usr/share/icons/hicolor/512x512/apps
    /usr/share/icons/hicolor/scalable
    /usr/share/icons/hicolor/scalable/apps
    /usr/share/metainfo
  )
  if(OBS_BRAND_RUST)
    set(CPACK_RPM_PACKAGE_VENDOR "${OBS_PROJECT_DEVELOPER_NAME}")
    set(CPACK_RPM_PACKAGE_URL "${OBS_PROJECT_HOMEPAGE}")
    # Started at run time, so RPM auto-req cannot discover them: xdg-open for
    # Show Recordings and links, portals and a backend for Wayland capture.
    set(
      CPACK_RPM_PACKAGE_RECOMMENDS
      "xdg-utils, xdg-desktop-portal, (xdg-desktop-portal-gtk or xdg-desktop-portal-gnome or xdg-desktop-portal-kde)"
    )
    set(CPACK_RPM_PACKAGE_SUGGESTS "v4l2loopback")
    # Keep private libobs/plugin libraries isolated from Fedora's upstream
    # obs-studio-libs package so obs-studio-rust installs side-by-side cleanly.
    set(
      CPACK_RPM_SPEC_MORE_DEFINE
      "%global __provides_exclude_from ^${CMAKE_INSTALL_PREFIX}/${OBS_LIBRARY_DESTINATION}/.*$\n%global __requires_exclude ^(libobs|libobs-frontend-api|libobs-opengl|libobs-scripting|libobsglad)\\.so.*$"
    )
  else()
    set(CPACK_RPM_PACKAGE_VENDOR "${OBS_COMPANY_NAME}")
    set(CPACK_RPM_PACKAGE_URL "${OBS_WEBSITE}")
  endif()
  if(OBS_BRAND_RUST AND OBS_RUST_RELEASE_VERSION)
    include(rpm-version)
    obs_rpm_version(CPACK_RPM_PACKAGE_VERSION CPACK_RPM_PACKAGE_EPOCH)
  else()
    string(REGEX REPLACE "-" "~" CPACK_RPM_PACKAGE_VERSION "${CPACK_PACKAGE_VERSION}")
  endif()
elseif(OS_FREEBSD)
  set(CPACK_GENERATOR "FREEBSD")

  set(CPACK_FREEBSD_PACKAGE_MAINTAINER "${OBS_COMPANY_NAME}")
  set(CPACK_FREEBSD_PACKAGE_LICENSE "GPLv2")

  set(
    CPACK_FREEBSD_PACKAGE_DEPS
    "audio/alsa-lib"
    "audio/fdk-aac"
    "audio/jack"
    "audio/pulseaudio"
    "audio/sndio"
    "devel/jansson"
    "devel/libpci"
    "devel/libsysinfo"
    "devel/nlohmann-json"
    "devel/qt6-base"
    "devel/qt6-svg"
    "devel/swig"
    "devel/websocketpp"
    "ftp/curl"
    "graphics/mesa-libs"
    "graphics/qr-code-generator"
    "lang/luajit"
    "lang/python39"
    "misc/e2fsprogs-libuuid"
    "multimedia/ffmpeg"
    "multimedia/librist"
    "multimedia/pipewire"
    "multimedia/v4l_compat"
    "multimedia/vlc"
    "net/asio"
    "www/libdatachannel"
    "www/srt"
  )
endif()

include(CPack)
