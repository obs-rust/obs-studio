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

void setupDockAction(QDockWidget *dock)
{
	QAction *action = dock->toggleViewAction();

	auto neverDisable = [action]() {
		QSignalBlocker block(action);
		action->setEnabled(true);
	};

	auto newToggleView = [dock](bool check) {
		QSignalBlocker block(dock);
		dock->setVisible(check);
	};

	// Replace the slot connected by default
	QObject::disconnect(action, &QAction::triggered, nullptr, 0);
	QObject::connect(action, &QAction::triggered, dock, newToggleView);

	// Make the action unable to be disabled
	QObject::connect(action, &QAction::enabledChanged, action, neverDisable);
}

/* Reset Docks puts the docks outside the default layout away: floating,
 * centered on the main window, hidden. Last one first. */
template<typename Docks> static void PutAwayExtraDocks(QMainWindow *window, const Docks &docks)
{
	for (qsizetype i = docks.size() - 1; i >= 0; i--) {
		QDockWidget *dock = &*docks[i];
		dock->setVisible(true);
		dock->setFloating(true);
		dock->move(window->frameGeometry().topLeft() + window->rect().center() - dock->rect().center());
		dock->setVisible(false);
	}
}

bool OBSBasic::HasExtraDocks() const
{
#ifdef BROWSER_AVAILABLE
	if (!extraBrowserDocks.isEmpty()) {
		return true;
	}
#endif
	return !extraDocks.IsEmpty();
}

QList<QDockWidget *> OBSBasic::MainDocks() const
{
	return {ui->scenesDock, ui->sourcesDock, ui->mixerDock,     ui->transitionsDock,
		controlsDock,   statsDock,       portraitCanvasDock};
}

void OBSBasic::on_resetDocks_triggered(bool force)
{
	if (!force && HasExtraDocks()) {
		QMessageBox::StandardButton button =
			OBSMessageBox::question(this, QTStr("ResetUIWarning.Title"), QTStr("ResetUIWarning.Text"));

		if (button == QMessageBox::No) {
			return;
		}
	}

	PutAwayExtraDocks(this, extraDocks.Docks(ExtraDocks::Kind::Plugin));
	PutAwayExtraDocks(this, extraDocks.Docks(ExtraDocks::Kind::Custom));
#ifdef BROWSER_AVAILABLE
	PutAwayExtraDocks(this, extraBrowserDocks);
#endif
	statsDock->setVisible(false);
	statsDock->setFloating(true);
	if (portraitCanvasDock) {
		portraitCanvasDock->setVisible(false);
		portraitCanvasDock->setFloating(true);
	}
	ui->sideDocks->setChecked(true);

	dockLayout->Reset();

	activateWindow();
}

void OBSBasic::on_lockDocks_toggled(bool lock)
{
	/* Stats and Portrait Canvas can be closed; the other main docks cannot. */
	const QList<QDockWidget *> mainDocks = MainDocks();
	for (QDockWidget *dock : mainDocks) {
		dock->setFeatures(DockFeatures(lock, dock == statsDock || dock == portraitCanvasDock));
	}

	extraDocks.SetLocked(lock);

#ifdef BROWSER_AVAILABLE
	const QList<std::shared_ptr<QDockWidget>> &browserDocks = extraBrowserDocks;
	for (const std::shared_ptr<QDockWidget> &dock : browserDocks) {
		dock->setFeatures(DockFeatures(lock));
	}
#endif
}

void OBSBasic::on_sideDocks_toggled(bool side)
{
	config_set_bool(App()->GetUserConfig(), "BasicWindow", "SideDocks", side);

	setDockCornersVertical(side);
}

void OBSBasic::AddDockWidget(QDockWidget *dock, Qt::DockWidgetArea area, bool extraBrowser)
{
	if (dock->objectName().isEmpty()) {
		return;
	}

	const bool lock = ui->lockDocks->isChecked();

	/* A plugin's own QDockWidget too (obs-rust/obs-studio#5409, #5416, #5408). */
	DockWindow::SetUp(dock);
	setupDockAction(dock);
	dock->setFeatures(DockFeatures(lock));
	addDockWidget(area, dock);

#ifdef BROWSER_AVAILABLE
	if (extraBrowser && extraBrowserMenuDocksSeparator.isNull()) {
		extraBrowserMenuDocksSeparator = ui->menuDocks->addSeparator();
	}

	if (!extraBrowser && !extraBrowserMenuDocksSeparator.isNull()) {
		ui->menuDocks->insertAction(extraBrowserMenuDocksSeparator, dock->toggleViewAction());
	} else {
		ui->menuDocks->addAction(dock->toggleViewAction());
	}

	if (extraBrowser) {
		return;
	}
#else
	UNUSED_PARAMETER(extraBrowser);

	ui->menuDocks->addAction(dock->toggleViewAction());
#endif

	extraDocks.Add(dock, ExtraDocks::Kind::Plugin, lock);
}

void OBSBasic::RemoveDockWidget(const QString &name)
{
	extraDocks.Remove(this, name);
}

bool OBSBasic::IsDockObjectNameUsed(const QString &name)
{
	const QList<QDockWidget *> mainDocks = MainDocks();
	for (const QDockWidget *dock : mainDocks) {
		if (dock->objectName() == name) {
			return true;
		}
	}
	return extraDocks.Contains(name);
}

void OBSBasic::AddCustomDockWidget(QDockWidget *dock)
{
	DockWindow::SetUp(dock);

	// Prevent the object name from being changed
	connect(dock, &QObject::objectNameChanged, this, &OBSBasic::RepairCustomExtraDockName);

	extraDocks.Add(dock, ExtraDocks::Kind::Custom, ui->lockDocks->isChecked());
	addDockWidget(Qt::RightDockWidgetArea, dock);
}

void OBSBasic::setDockCornersVertical(bool vertical)
{
	if (vertical) {
		setCorner(Qt::TopLeftCorner, Qt::LeftDockWidgetArea);
		setCorner(Qt::TopRightCorner, Qt::RightDockWidgetArea);
		setCorner(Qt::BottomLeftCorner, Qt::LeftDockWidgetArea);
		setCorner(Qt::BottomRightCorner, Qt::RightDockWidgetArea);
	} else {
		setCorner(Qt::TopLeftCorner, Qt::TopDockWidgetArea);
		setCorner(Qt::TopRightCorner, Qt::TopDockWidgetArea);
		setCorner(Qt::BottomLeftCorner, Qt::BottomDockWidgetArea);
		setCorner(Qt::BottomRightCorner, Qt::BottomDockWidgetArea);
	}
}

void OBSBasic::RepairCustomExtraDockName()
{
	QDockWidget *dock = reinterpret_cast<QDockWidget *>(sender());
	const std::optional<QString> name = extraDocks.CustomName(dock);
	QSignalBlocker block(dock);

	if (!name) {
		blog(LOG_WARNING, "A custom dock got its object name changed");
		return;
	}

	blog(LOG_WARNING, "The custom dock '%s' got its object name restored", QT_TO_UTF8(name.value()));

	dock->setObjectName(name.value());
}
