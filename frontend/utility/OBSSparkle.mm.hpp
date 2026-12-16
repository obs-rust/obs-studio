#include "frontend/build/frontend-sparkle-arc-mm.pch.hpp"

OBSSparkle::OBSSparkle(const char *branch, QAction *checkForUpdatesAction)
{
	@autoreleasepool {
		updaterDelegate = [[OBSUpdateDelegate alloc] init];
		updaterDelegate.branch = [NSString stringWithUTF8String:branch];
		updaterDelegate.sparkleOwner = this;

		if (os_get_emulation_status()) {
			updaterDelegate.feedUrl =
				@"https://github.com/obs-rust/obs-studio/releases/latest/download/updates_arm64_v2.xml";
		} else {
			updaterDelegate.feedUrl = nil;
		}

		updaterDelegate.updaterController = [[SPUStandardUpdaterController alloc]
			initWithStartingUpdater:YES
				updaterDelegate:updaterDelegate
			     userDriverDelegate:nil];
		[updaterDelegate observeCanCheckForUpdatesWithAction:checkForUpdatesAction];
	}
}

void OBSSparkle::setBranch(const char *branch)
{
	updaterDelegate.branch = [NSString stringWithUTF8String:branch];
}

void OBSSparkle::checkForUpdates(bool manualCheck)
{
	@autoreleasepool {
		if (manualCheck) {
			[updaterDelegate.updaterController checkForUpdates:nil];
		} else {
			[updaterDelegate.updaterController.updater checkForUpdatesInBackground];
		}
	}
}

void OBSSparkle::notifyUpdateAvailable(const QString &version, const QString &channel)
{
	QMetaObject::invokeMethod(
		this, [this, version, channel]() { emit updateAvailable(version, channel); }, Qt::QueuedConnection);
}

void OBSSparkle::notifyNoUpdateAvailable()
{
	QMetaObject::invokeMethod(this, [this]() { emit noUpdateAvailable(); }, Qt::QueuedConnection);
}
