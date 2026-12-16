/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>
                          Zachary Lund <admin@computerquip.com>
                          Philippe Groarke <philippe.groarke@gmail.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "frontend/build/frontend-widgets.pch.hpp"

struct QCef;
struct QCefCookieManager;

extern QCef *cef;
extern QCefCookieManager *panel_cookies;

using namespace std;

namespace {

QPointer<OBSWhatsNew> obsWhatsNew;

template<typename OBSRef> struct UpdaterSignalContainer {
	OBSRef ref;
	vector<shared_ptr<OBSSignal>> handlers;
};
} // namespace

void OBSBasic::ReceivedIntroJson(const std::string &text)
{
#ifdef WHATSNEW_ENABLED
	if (isClosing()) {
		return;
	}

	WhatsNewList items;
	try {
		nlohmann::json json = nlohmann::json::parse(text);
		items = json.get<WhatsNewList>();
	} catch (nlohmann::json::exception &e) {
		blog(LOG_WARNING, "Parsing whatsnew data failed: %s", e.what());
		return;
	}

	std::string info_url;
	int info_increment = -1;

	/* check to see if there's an info page for this version */
	for (const WhatsNewItem &item : items) {
		if (item.os) {
			WhatsNewPlatforms platforms = *item.os;
			if (!IsWhatsNewItemForPlatform(platforms.windows, platforms.macos, platforms.linux)) {
				continue;
			}
		}

		int major = 0;
		int minor = 0;

		sscanf(item.version.c_str(), "%d.%d", &major, &minor);
		if (major == LIBOBS_API_MAJOR_VER && minor == LIBOBS_API_MINOR_VER &&
		    item.RC == OBS_RELEASE_CANDIDATE && item.Beta == OBS_BETA) {
			info_url = item.url;
			info_increment = item.increment;
		}
	}

	/* this version was not found, or no info for this version */
	if (info_increment == -1) {
		return;
	}

#if OBS_RELEASE_CANDIDATE > 0
	constexpr const char *lastInfoVersion = "InfoLastRCVersion";
#elif OBS_BETA > 0
	constexpr const char *lastInfoVersion = "InfoLastBetaVersion";
#else
	constexpr const char *lastInfoVersion = "InfoLastVersion";
#endif
	constexpr uint64_t currentVersion = (uint64_t)LIBOBS_API_VER << 16ULL | OBS_RELEASE_CANDIDATE << 8ULL |
					    OBS_BETA;
	uint64_t lastVersion = config_get_uint(App()->GetAppConfig(), "General", lastInfoVersion);
	int current_version_increment = -1;

	if ((lastVersion & ~0xFFFF0000ULL) < (currentVersion & ~0xFFFF0000ULL)) {
		config_set_int(App()->GetAppConfig(), "General", "InfoIncrement", -1);
		config_set_uint(App()->GetAppConfig(), "General", lastInfoVersion, currentVersion);
	} else {
		current_version_increment = config_get_int(App()->GetAppConfig(), "General", "InfoIncrement");
	}

	if (info_increment <= current_version_increment) {
		return;
	}

	config_set_int(App()->GetAppConfig(), "General", "InfoIncrement", info_increment);
	config_save_safe(App()->GetAppConfig(), "tmp", nullptr);

	cef->init_browser();

	WhatsNewBrowserInitThread *wnbit = new WhatsNewBrowserInitThread(QT_UTF8(info_url.c_str()));

	connect(wnbit, &WhatsNewBrowserInitThread::Result, this, &OBSBasic::ShowWhatsNew, Qt::QueuedConnection);

	whatsNewInitThread.reset(wnbit);
	whatsNewInitThread->start();

#else
	UNUSED_PARAMETER(text);
#endif
}

void OBSBasic::ShowWhatsNew(const QString &url)
{
#ifdef BROWSER_AVAILABLE
	if (isClosing()) {
		return;
	}

	if (obsWhatsNew) {
		obsWhatsNew->close();
	}

	obsWhatsNew = new OBSWhatsNew(this, QT_TO_UTF8(url));
#else
	UNUSED_PARAMETER(url);
#endif
}

void OBSBasic::TimedCheckForUpdates()
{
	if (App()->IsUpdaterDisabled()) {
		return;
	}
	if (!config_get_bool(App()->GetAppConfig(), "General", "EnableAutoUpdates")) {
		return;
	}

#if defined(ENABLE_SPARKLE_UPDATER)
	CheckForUpdates(false);
#else
	if (!PlatformSupportsBuiltinUpdater()) {
		return;
	}

	long long lastUpdate = config_get_int(App()->GetAppConfig(), "General", "LastUpdateCheck");
	uint32_t lastVersion = static_cast<uint32_t>(config_get_int(App()->GetAppConfig(), "General", "LastVersion"));

	if (lastVersion < LIBOBS_API_VER) {
		lastUpdate = 0;
		config_set_int(App()->GetAppConfig(), "General", "LastUpdateCheck", 0);
	}

	long long t = (long long)time(nullptr);
	if (ShouldRunScheduledUpdateCheck(t, lastUpdate, lastVersion, LIBOBS_API_VER, kObsRustUpdateCheckIntervalSec)) {
		CheckForUpdates(false);
	}
#endif
}

void OBSBasic::CheckForUpdates(bool manualUpdate)
{
	if (PlatformSupportsBuiltinUpdater()) {
		if (updateCheckThread && updateCheckThread->isRunning()) {
			return;
		}
		QThread *thread = CreatePlatformUpdateThread(manualUpdate, false);
		if (!thread) {
			return;
		}
		if (ui->actionCheckForUpdates) {
			ui->actionCheckForUpdates->setEnabled(false);
		}
		if (ui->actionRepair) {
			ui->actionRepair->setEnabled(false);
		}
		updateCheckThread.reset(thread);
		updateCheckThread->start();
		return;
	}

#if defined(ENABLE_SPARKLE_UPDATER)
	if (ui->actionCheckForUpdates) {
		ui->actionCheckForUpdates->setEnabled(false);
	}

	if (updateCheckThread && updateCheckThread->isRunning()) {
		return;
	}

	MacUpdateThread *mut = new MacUpdateThread(manualUpdate);
	connect(mut, &MacUpdateThread::Result, this, &OBSBasic::MacBranchesFetched, Qt::QueuedConnection);
	updateCheckThread.reset(mut);
	updateCheckThread->start();
#else
	UNUSED_PARAMETER(manualUpdate);
#endif
}

void OBSBasic::MacBranchesFetched(const QString &branch, bool manualUpdate)
{
#ifdef ENABLE_SPARKLE_UPDATER
	static OBSSparkle *updater;

	if (!updater) {
		updater = new OBSSparkle(QT_TO_UTF8(branch), ui->actionCheckForUpdates);
		connect(updater, &OBSSparkle::updateAvailable, this,
			[this](const QString &version, const QString &channel) {
#ifdef OBS_RUST_VERSION
				const QString current = QStringLiteral(OBS_RUST_VERSION);
#else
				const QString current = QString::fromStdString(App()->GetVersionString(false));
#endif
				NotifyUpdateAvailable(version, current, channel, QString(), QString(), QString(),
						      false);
			});
		connect(updater, &OBSSparkle::noUpdateAvailable, this, &OBSBasic::ClearAvailableUpdate);
		if (ShouldTriggerSparkleCheckAfterInit(manualUpdate)) {
			updater->checkForUpdates(true);
		}
		return;
	}

	updater->setBranch(QT_TO_UTF8(branch));
	updater->checkForUpdates(manualUpdate);
#else
	UNUSED_PARAMETER(branch);
	UNUSED_PARAMETER(manualUpdate);
#endif
}

void OBSBasic::NotifyUpdateAvailable(const QString &version, const QString &currentVersion, const QString &channel,
				     const QString &tag, const QString &releaseUrl, const QString &notesHtml,
				     bool downloadOnly)
{
	if (isClosing()) {
		return;
	}
	hasPendingUpdate = true;
	pendingUpdate.version = version;
	pendingUpdate.currentVersion = currentVersion;
	pendingUpdate.channel = channel;
	pendingUpdate.tag = tag;
	pendingUpdate.releaseUrl = releaseUrl;
	pendingUpdate.notesHtml = notesHtml;
	pendingUpdate.downloadOnly = downloadOnly;

	if (ui && ui->statusbar) {
		ui->statusbar->ShowUpdateBadge(version, currentVersion, channel);
	}
}

void OBSBasic::ClearAvailableUpdate()
{
	hasPendingUpdate = false;
	pendingUpdate = {};
	if (ui && ui->statusbar) {
		ui->statusbar->HideUpdateBadge();
	}
}

void OBSBasic::ShowPendingUpdateDialog()
{
	if (isClosing() || !hasPendingUpdate) {
		return;
	}

	if (!pendingUpdate.downloadOnly) {
		CheckForUpdates(true);
		return;
	}

	OBSUpdate updateDlg(this, true, pendingUpdate.notesHtml, QTStr("Updater.DownloadUpdate"), true);
	const int result = updateDlg.exec();

	if (result == OBSUpdate::Yes) {
		if (!pendingUpdate.releaseUrl.isEmpty()) {
			QDesktopServices::openUrl(QUrl(pendingUpdate.releaseUrl));
		}
	} else if (result == OBSUpdate::No) {
		config_set_int(App()->GetAppConfig(), "General", "LastUpdateCheck",
			       static_cast<long long>(time(nullptr)));
	} else if (result == OBSUpdate::Skip) {
		config_set_string(App()->GetAppConfig(), "General", "SkipUpdateVersion",
				  QT_TO_UTF8(pendingUpdate.version));
		ClearAvailableUpdate();
	}
}

void OBSBasic::OnUpdateBadgeClicked()
{
	if (hasPendingUpdate && pendingUpdate.downloadOnly) {
		ShowPendingUpdateDialog();
		return;
	}
	CheckForUpdates(true);
}
