/* Precompiled header (BUILD.md) for the frontend unity groups
 * frontend.linux-updatethread. C++. Every implementation file in them includes this header and
 * nothing else: the includes and macro setup below are theirs, in group and
 * file order. */

#pragma once

/* utility/LinuxUpdateThread.cpp */
#include "frontend/utility/LinuxUpdateThread.hpp"

#include <OBSApp.hpp>
#include <utility/ObsRustUpdateManifest.hpp>
#include <utility/UiThreadDialog.hpp>
#include <utility/WhatsNewInfoThread.hpp>
#include <utility/obs-rust-update.hpp>
#include <utility/update-helpers.hpp>
#include <widgets/OBSBasic.hpp>

#include <qt-wrappers.hpp>

#include <ctime>
#include <string>

/* The classes' own headers, which their moc output used to include. */
#include "frontend/utility/LinuxUpdateThread.hpp"
