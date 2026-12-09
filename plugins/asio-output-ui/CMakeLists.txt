cmake_minimum_required(VERSION 3.28...3.30)

if(NOT ENABLE_FRONTEND)
  return()
endif()

find_package(Qt6 REQUIRED Widgets)

if(NOT TARGET OBS::properties-view)
  add_subdirectory("${CMAKE_SOURCE_DIR}/shared/properties-view" "${CMAKE_BINARY_DIR}/shared/properties-view")
endif()

add_library(asio-output-ui MODULE)
add_library(OBS::asio-output-ui ALIAS asio-output-ui)
obs_msvc_exempt_c4201(asio-output-ui)

target_sources(asio-output-ui PRIVATE ASIOSettingsDialog.h build/asio-output-ui.core+.hpp.cpp forms/output.ui)

target_link_libraries(asio-output-ui PRIVATE OBS::libobs OBS::frontend-api OBS::properties-view Qt::Widgets)

configure_file(cmake/windows/obs-module.rc.in asio-output-ui.rc)
target_sources(asio-output-ui PRIVATE asio-output-ui.rc)

set_property(TARGET asio-output-ui APPEND PROPERTY AUTORCC_OPTIONS --format-version 1)

set_target_properties_obs(
  asio-output-ui
  PROPERTIES FOLDER plugins/win-asio
             PREFIX ""
             AUTOMOC ON
             AUTOUIC ON
             AUTORCC ON
             AUTOUIC_SEARCH_PATHS forms
)
