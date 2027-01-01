#include "frontend/build/frontend-sparkle.pch.hpp"

static const char *MAC_BRANCHES_URL = "https://github.com/obs-rust/obs-studio/releases/latest/download/branches.json";
static const char *MAC_DEFAULT_BRANCH = "stable";

bool GetBranch(std::string &selectedBranch)
{
	const char *config_branch = config_get_string(App()->GetAppConfig(), "General", "UpdateBranch");
	if (!config_branch) {
		return true;
	}

	bool found = false;
	for (const UpdateBranch &branch : App()->GetBranches()) {
		if (branch.name != config_branch) {
			continue;
		}
		/* A branch that is found but disabled will just silently fall back to
		 * the default. But if the branch was removed entirely, the user should
		 * be warned, so leave this false *only* if the branch was removed. */
		found = true;

		if (branch.is_enabled) {
			selectedBranch = branch.name.toStdString();
		}
		break;
	}

	return found;
}

void MacUpdateThread::run()
try {
	std::string text;
	std::string branch = MAC_DEFAULT_BRANCH;

	/* ----------------------------------- *
	 * get branches from server            */

	if (FetchAndVerifyFile("branches", "obs-studio/updates/branches.json", MAC_BRANCHES_URL, &text)) {
		App()->SetBranchData(text);
	}

	/* ----------------------------------- *
	 * Validate branch selection           */

	/* Stable or nightly (#1759). Anything else, such as the "beta" a
	 * pre-release sets on its first start, falls back to stable silently,
	 * as the Windows updater does (#2388). */
	if (!GetBranch(branch) || !ObsRustUpdateBranchIsKnown(branch)) {
		config_set_string(App()->GetAppConfig(), "General", "UpdateBranch", MAC_DEFAULT_BRANCH);
		branch = MAC_DEFAULT_BRANCH;
	}

	emit Result(QString::fromStdString(branch), manualUpdate);

} catch (std::string &text) {
	blog(LOG_WARNING, "%s: %s", __FUNCTION__, text.c_str());
}
