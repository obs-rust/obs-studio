#pragma once

/* Stand-in for the frontend's header: just what OBSBasic_SysTray.cpp.hpp uses,
 * with a tray that writes down when it is shown instead of asking the
 * desktop. For frontend/tests/test_system_tray_start.cpp. */
#include <QAction>
#include <QIcon>
#include <QMenu>
#include <QPointer>
#include <QSystemTrayIcon>
#include <QTimer>
#include <QWidget>

#include <cstring>

struct RecordingTray : QSystemTrayIcon {
	static inline int created, shown, hidden;
	static inline bool available = true;
	bool visible = false;

	RecordingTray(const QIcon &icon, QObject *parent) : QSystemTrayIcon(icon, parent) { created++; }
	void show()
	{
		shown += !visible;
		visible = true;
	}
	void hide()
	{
		hidden += visible;
		visible = false;
	}
	bool isVisible() const { return visible; }
	void showMessage(const QString &, const QString &, const QIcon &, int) {}
	void showMessage(const QString &, const QString &, MessageIcon, int) {}
	static bool isSystemTrayAvailable() { return available; }
};
#define QSystemTrayIcon RecordingTray

struct FakeConfig {
	bool enabled = true;
	bool whenStarted = false;
};
inline bool config_get_bool(const FakeConfig *config, const char *, const char *name)
{
	return std::strcmp(name, "SysTrayEnabled") == 0       ? config->enabled
	       : std::strcmp(name, "SysTrayWhenStarted") == 0 ? config->whenStarted
							      : false;
}

struct FakeApp {
	FakeConfig config;
	bool quitting = false;
	const FakeConfig *GetUserConfig() const { return &config; }
	bool quitRequested() const { return quitting; }
};
inline FakeApp fakeApp;
inline FakeApp *App()
{
	return &fakeApp;
}

inline QString QTStr(const char *name)
{
	return QString::fromUtf8(name);
}

enum class TrayIconState { Idle };
inline QIcon GetPlatformTrayIcon(TrayIconState)
{
	return {};
}
inline QString GetPlatformForeignDisplay()
{
	return {};
}
inline bool PlatformTrayActivationTogglesWindow()
{
	return true;
}
inline bool dockIconVisible = true;
inline void SetPlatformDockIconVisible(bool visible)
{
	dockIconVisible = visible;
}
namespace DisplayIdentity {
inline QString TrayTooltip(const QString &name, const QString &, const QString &)
{
	return name;
}
} // namespace DisplayIdentity

struct FakeOutputHandler {
	void *replayBuffer = nullptr;
};

class OBSBasic : public QWidget {
public:
	QPointer<QSystemTrayIcon> trayIcon;
	QPointer<QMenu> trayMenu, previewProjector, studioProgramProjector;
	QPointer<QAction> showHide, sysTrayStream, sysTrayRecord, sysTrayReplayBuffer, sysTrayVirtualCam;
	QAction *exit = nullptr;
	FakeOutputHandler *outputHandler = nullptr;
	bool vcamEnabled = true;
	bool previewEnabled = true;

	bool closing = false;
	bool active = false;
	bool previewShown = true;
	int activations = 0;
	int activeIcons = 0;

	bool isClosing() { return closing; }
	bool Active() const { return active; }
	bool StreamingActive() const { return false; }
	bool RecordingActive() const { return false; }
	bool ReplayBufferActive() const { return false; }
	bool VirtualCamActive() const { return false; }
	void OnActivate(bool) { activations++; }
	void SetTrayIconActive() { activeIcons += trayIcon && trayIcon->isVisible(); }
	void EnablePreviewDisplay(bool enable) { previewShown = enable; }
	void ToggleShowHide() {}
	void StreamActionTriggered() {}
	void RecordActionTriggered() {}
	void ReplayBufferActionTriggered() {}
	void VirtualCamActionTriggered() {}
	void OpenPreviewProjector() {}
	void OpenPreviewWindow() {}
	void OpenStudioProgramProjector() {}
	void OpenStudioProgramWindow() {}

	void SystemTrayInit();
	void SystemTray(bool firstStarted);
	void ShowSystemTrayLater();
	void IconActivated(QSystemTrayIcon::ActivationReason reason);
	void SysTrayNotify(const QString &text, QSystemTrayIcon::MessageIcon n);
	bool sysTrayMinimizeToTray();
	void updateSysTrayProjectorMenu();
};

template<typename Slot> void AddProjectorMenuMonitors(QMenu *, OBSBasic *, Slot) {}
