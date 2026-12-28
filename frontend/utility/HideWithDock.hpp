/******************************************************************************
    Copyright (C) 2026 obs-rust contributors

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

#pragma once

#include <QDockWidget>
#include <QWidget>

/* Hides `widget`, a native window inside `dock`, while the dock is closed or
 * behind another tab, and shows it again with the dock.
 *
 * Qt does not hide a dock that is behind another tab, it moves it out of the
 * window. On Wayland a native child is a surface of its own that stays where
 * it was, on top of the dock in front (#7665). The widget keeps its place in
 * the layout, so nothing moves when it comes back. */
inline void HideWithDock(QDockWidget *dock, QWidget *widget)
{
	QSizePolicy policy = widget->sizePolicy();
	policy.setRetainSizeWhenHidden(true);
	widget->setSizePolicy(policy);
	QObject::connect(dock, &QDockWidget::visibilityChanged, widget, &QWidget::setVisible);
	/* Qt does not signal this for a dock that was behind a tab. */
	QObject::connect(dock, &QDockWidget::topLevelChanged, widget, [widget](bool floating) {
		if (floating) {
			widget->show();
		}
	});
}
