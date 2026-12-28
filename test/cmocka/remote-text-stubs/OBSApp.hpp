/* Test stand-in for frontend/OBSApp.hpp, for test_remote_header_write: only
 * what utility/RemoteTextThread.cpp uses from it. */

#pragma once

#include <string>

class OBSApp {
public:
	std::string GetVersionString(bool = true) const { return "test"; }
};

OBSApp *App();
