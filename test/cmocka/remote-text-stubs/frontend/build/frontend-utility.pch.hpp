/* Test stand-in for frontend/build/frontend-utility.pch.hpp, for
 * test_remote_header_write: only the includes utility/RemoteTextThread.cpp
 * takes from it. This directory comes first on the test's include path. */

#pragma once

#include <string>
#include <vector>

#include "frontend/utility/RemoteTextThread.hpp"
#include "shared/file-updater/file-updater/curl-accept-encoding.h"
#include <OBSApp.hpp>

#include <util/base.h>
#include <util/curl/curl-helper.h>

#include <iterator>
