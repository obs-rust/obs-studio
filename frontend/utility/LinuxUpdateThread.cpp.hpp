#include "frontend/build/frontend-linux-updatethread.pch.hpp"

/* OBS-Studio-Rust Linux update checker (#6911): verifies the RSA-signed
 * manifest.json (+ .sig, OBSPublicRSAKey.pem) published for both Stable
 * (releases/latest/download/) and Nightly (releases/download/continuous/).
 * Linux packages span AppImage, .deb, and Flatpak, so this checker notifies
 * via the status-bar indicator and directs users to the verified GitHub
 * release page without ever overwriting binaries in place. */

namespace {

const char *CurrentLinuxObsRustVersion()
{
#ifdef OBS_RUST_VERSION
	return OBS_RUST_VERSION;
#else
	return "";
#endif
}

QString ChannelDisplayLabel(const std::string &branch)
{
	const char *key = branch == OBS_RUST_NIGHTLY_BRANCH ? "Basic.Settings.General.ChannelName.nightly"
							    : "Basic.Settings.General.ChannelName.stable";
	QString label = QTStr(key);
	if (label.startsWith("Basic.Settings.")) {
		return branch == OBS_RUST_NIGHTLY_BRANCH ? QStringLiteral("Nightly") : QStringLiteral("Stable");
	}
	return label;
}

std::string ResolveConfiguredBranch()
{
	const char *configBranch = config_get_string(App()->GetAppConfig(), "General", "UpdateBranch");
	const std::string branch = NormalizeObsRustBranch(configBranch);
	if (configBranch && branch != configBranch) {
		config_set_string(App()->GetAppConfig(), "General", "UpdateBranch", branch.c_str());
	}
	return branch;
}

void ClearMainWindowUpdateBadge()
{
	if (OBSBasic *main = OBSBasic::Get()) {
		QMetaObject::invokeMethod(main, &OBSBasic::ClearAvailableUpdate, Qt::QueuedConnection);
	}
}

void NotifyMainWindowUpdate(const ObsRustUpdateInfo &release, const std::string &current, const std::string &branch,
			    bool showDialog)
{
	OBSBasic *main = OBSBasic::Get();
	if (!main) {
		return;
	}
	const std::string html = FormatObsRustUpdateNotesHtml(release, current, true);
	QMetaObject::invokeMethod(main, &OBSBasic::NotifyUpdateAvailable, Qt::QueuedConnection,
				  QString::fromStdString(release.version), QString::fromStdString(current),
				  QString::fromStdString(branch), QString::fromStdString(release.tag),
				  QString::fromStdString(release.releaseUrl), QString::fromStdString(html), true);
	if (showDialog) {
		QMetaObject::invokeMethod(main, &OBSBasic::ShowPendingUpdateDialog, Qt::QueuedConnection);
	}
}

} // namespace

void LinuxUpdateThread::infoMsg(const QString &title, const QString &text)
{
	OBSMessageBox::information(App()->GetMainWindow(), title, text);
}

void LinuxUpdateThread::info(const QString &title, const QString &text)
{
	QMetaObject::invokeMethod(this, &LinuxUpdateThread::infoMsg, Qt::BlockingQueuedConnection, title, text);
}

void LinuxUpdateThread::notifyNoUpdates(const std::string &current, const std::string &branch)
{
	if (!manualUpdate) {
		return;
	}
	info(QTStr("Updater.NoUpdatesAvailable.Title"),
	     QTStr("Updater.NoUpdatesAvailable.Details")
		     .arg(QString::fromStdString(current), ChannelDisplayLabel(branch)));
}

static bool FetchLinuxManifest(const std::string &branch, std::string &text)
{
	const std::string manifestUrl = ObsRustFeedUrl(OBS_RUST_STABLE_FEED_URL "manifest.json", branch);
	const std::string manifestCache = branch == OBS_RUST_STABLE_BRANCH
						  ? "obs-studio/updates/manifest.json"
						  : "obs-studio/updates/manifest-" + branch + ".json";
	return FetchAndVerifyFile("manifest", manifestCache.c_str(), manifestUrl.c_str(), &text);
}

void LinuxUpdateThread::run()
try {
	struct FinishedTrigger {
		inline ~FinishedTrigger()
		{
			if (OBSBasic *main = OBSBasic::Get()) {
				QMetaObject::invokeMethod(main, &OBSBasic::updateCheckFinished);
			}
		}
	} finishedTrigger;

	const std::string current = CurrentLinuxObsRustVersion();
	if (!ObsRustVersionIsValid(current)) {
		if (manualUpdate) {
			info(QTStr("Updater.NoUpdatesAvailable.Title"), QTStr("Updater.NoUpdatesAvailable.Text"));
		}
		throw std::string("Not an OBS-Studio-Rust release build; no update feed");
	}

	std::string text;
	if (FetchAndVerifyFile("branches", "obs-studio/updates/branches.json", OBS_RUST_STABLE_FEED_URL "branches.json",
			       &text)) {
		App()->SetBranchData(text);
	}

	const std::string branch = ResolveConfiguredBranch();
	text.clear();
	if (!FetchLinuxManifest(branch, text)) {
		notifyNoUpdates(current, branch);
		return;
	}

	ObsRustUpdateInfo release;
	std::string parseError;
	if (!ParseObsRustManifestMetadata(text, release, parseError)) {
		throw parseError;
	}
	release.channel = branch;

	const char *skipUpdateVer = config_get_string(App()->GetAppConfig(), "General", "SkipUpdateVersion");
	const ObsRustUpdateDecision decision =
		DecideObsRustUpdate(current, release.version, skipUpdateVer ? skipUpdateVer : "", manualUpdate);

	blog(LOG_INFO, "Update check: running %s, latest %s release %s", current.c_str(), branch.c_str(),
	     release.version.c_str());

	if (!manualUpdate) {
		config_set_int(App()->GetAppConfig(), "General", "LastUpdateCheck",
			       static_cast<long long>(time(nullptr)));
	}

	if (decision != ObsRustUpdateDecision::UpdateAvailable) {
		ClearMainWindowUpdateBadge();
		if (decision == ObsRustUpdateDecision::UpToDate) {
			notifyNoUpdates(current, branch);
		}
		return;
	}

	NotifyMainWindowUpdate(release, current, branch, manualUpdate);
} catch (std::string &text) {
	blog(LOG_WARNING, "%s: %s", __FUNCTION__, text.c_str());
}
