#pragma once

/* What the user is told when this computer has no Virtual Camera output
 * (#8466). The host supplies it (GetPlatformVCamUnavailableHint() in
 * platform.hpp); the button and the dialog are shared. */
struct VCamUnavailableHint {
	/* Locale key of the rich text that says what is missing and how to get
	 * it. nullptr: nothing to say, and the button stays hidden. */
	const char *text = nullptr;
	/* The page with the full instructions. */
	const char *helpUrl = nullptr;
};
