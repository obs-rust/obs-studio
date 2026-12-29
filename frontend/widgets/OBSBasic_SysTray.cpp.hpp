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

extern bool opt_minimize_tray;

void OBSBasic::SystemTrayInit()
{
	trayIcon = new QSystemTrayIcon(QIcon::fromTheme("obs-tray", GetPlatformTrayIcon(TrayIconState::Idle)), this);
	const auto foreignDisplay = GetPlatformForeignDisplay();
	trayIcon->setToolTip(
		DisplayIdentity::TrayTooltip("OBS Studio", foreignDisplay, QTStr("Basic.SystemTray.DisplayTooltip")));

	trayMenu = new QMenu(this);
	if (!foreignDisplay.isEmpty()) {
		auto *displayInfo = trayMenu->addAction(QTStr("Basic.SystemTray.ForeignDisplay").arg(foreignDisplay));
		displayInfo->setEnabled(false);
		trayMenu->addSeparator();
	}

	showHide = new QAction(QTStr("Basic.SystemTray.Show"), trayMenu);
	sysTrayStream = new QAction(
		StreamingActive() ? QTStr("Basic.Main.StopStreaming") : QTStr("Basic.Main.StartStreaming"), trayMenu);
	sysTrayRecord = new QAction(
		RecordingActive() ? QTStr("Basic.Main.StopRecording") : QTStr("Basic.Main.StartRecording"), trayMenu);
	sysTrayReplayBuffer = new QAction(ReplayBufferActive() ? QTStr("Basic.Main.StopReplayBuffer")
							       : QTStr("Basic.Main.StartReplayBuffer"),
					  trayMenu);
	sysTrayVirtualCam = new QAction(VirtualCamActive() ? QTStr("Basic.Main.StopVirtualCam")
							   : QTStr("Basic.Main.StartVirtualCam"),
					trayMenu);
	exit = new QAction(QTStr("Exit"), trayMenu);

	previewProjector = new QMenu(QTStr("Projector.Open.Preview"), trayMenu);
	studioProgramProjector = new QMenu(QTStr("Projector.Open.Program"), trayMenu);
	OBSBasic::updateSysTrayProjectorMenu();

	trayMenu->addAction(showHide);
	trayMenu->addSeparator();
	trayMenu->addMenu(previewProjector);
	trayMenu->addMenu(studioProgramProjector);
	trayMenu->addSeparator();
	trayMenu->addAction(sysTrayStream);
	trayMenu->addAction(sysTrayRecord);
	trayMenu->addAction(sysTrayReplayBuffer);
	trayMenu->addAction(sysTrayVirtualCam);
	trayMenu->addSeparator();
	trayMenu->addAction(exit);
	trayIcon->setContextMenu(trayMenu);

	if (outputHandler && !outputHandler->replayBuffer) {
		sysTrayReplayBuffer->setEnabled(false);
	}

	sysTrayVirtualCam->setEnabled(vcamEnabled);

	connect(trayIcon.data(), &QSystemTrayIcon::activated, this, &OBSBasic::IconActivated);
	connect(showHide, &QAction::triggered, this, &OBSBasic::ToggleShowHide);
	connect(sysTrayStream, &QAction::triggered, this, &OBSBasic::StreamActionTriggered);
	connect(sysTrayRecord, &QAction::triggered, this, &OBSBasic::RecordActionTriggered);
	connect(sysTrayReplayBuffer.data(), &QAction::triggered, this, &OBSBasic::ReplayBufferActionTriggered);
	connect(sysTrayVirtualCam.data(), &QAction::triggered, this, &OBSBasic::VirtualCamActionTriggered);
	connect(exit, &QAction::triggered, this, &OBSBasic::close);
}

void OBSBasic::IconActivated(QSystemTrayIcon::ActivationReason reason)
{
	OBSBasic::updateSysTrayProjectorMenu();

	if (PlatformTrayActivationTogglesWindow() && reason == QSystemTrayIcon::Trigger) {
		EnablePreviewDisplay(previewEnabled && !isVisible());
		ToggleShowHide();
	}
}

void OBSBasic::SysTrayNotify(const QString &text, QSystemTrayIcon::MessageIcon n)
{
	if (trayIcon && trayIcon->isVisible() && QSystemTrayIcon::supportsMessages()) {
		QSystemTrayIcon::MessageIcon icon = QSystemTrayIcon::MessageIcon(n);
		trayIcon->showMessage("OBS Studio", text, icon, 10000);
	}
}

void OBSBasic::SystemTray(bool firstStarted)
{
	if (!QSystemTrayIcon::isSystemTrayAvailable()) {
		return;
	}
	if (!trayIcon && !firstStarted) {
		return;
	}

	bool sysTrayWhenStarted = config_get_bool(App()->GetUserConfig(), "BasicWindow", "SysTrayWhenStarted");
	bool sysTrayEnabled = config_get_bool(App()->GetUserConfig(), "BasicWindow", "SysTrayEnabled");

	if (firstStarted) {
		/* Not shown yet, see ShowSystemTrayLater(). */
		SystemTrayInit();
		if (sysTrayEnabled && (sysTrayWhenStarted || opt_minimize_tray)) {
			EnablePreviewDisplay(false);
			SetPlatformDockIconVisible(false);
			opt_minimize_tray = false;
		}
	} else if (sysTrayEnabled) {
		trayIcon->show();
	} else {
		trayIcon->hide();
	}

	if (isVisible()) {
		showHide->setText(QTStr("Basic.SystemTray.Hide"));
	} else {
		showHide->setText(QTStr("Basic.SystemTray.Show"));
	}
}

/* The last step of OBSInit(). Showing the icon waits for the desktop's answer,
 * and on macOS that once never came while the event loop was not running yet
 * (#3241). */
void OBSBasic::ShowSystemTrayLater()
{
	QTimer::singleShot(0, this, [this]() {
		if (isClosing() || App()->quitRequested()) {
			return;
		}
		SystemTray(false);
		/* An output that started meanwhile found no visible icon. */
		if (Active()) {
			SetTrayIconActive();
		}
	});
}

bool OBSBasic::sysTrayMinimizeToTray()
{
	return config_get_bool(App()->GetUserConfig(), "BasicWindow", "SysTrayMinimizeToTray");
}

void OBSBasic::updateSysTrayProjectorMenu()
{
	previewProjector->clear();
	studioProgramProjector->clear();
	AddProjectorMenuMonitors(previewProjector, this, &OBSBasic::OpenPreviewProjector);
	previewProjector->addSeparator();
	previewProjector->addAction(QTStr("Projector.Window"), this, &OBSBasic::OpenPreviewWindow);
	AddProjectorMenuMonitors(studioProgramProjector, this, &OBSBasic::OpenStudioProgramProjector);
	studioProgramProjector->addSeparator();
	studioProgramProjector->addAction(QTStr("Projector.Window"), this, &OBSBasic::OpenStudioProgramWindow);
}
