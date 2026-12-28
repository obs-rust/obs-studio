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

#include <QEvent>
#include <QMainWindow>
#include <QMargins>

/* The size a main window lays its contents out at. */
inline QSize LayoutSize(const QMainWindow *window)
{
	return window->contentsRect().size();
}

/* Lays the contents of `window` out at its minimum size while a window manager
 * keeps it smaller, so what does not fit is cut off at the right and the
 * bottom. Without this the docks keep their minimum sizes in the space there
 * is, and cover each other and the status bar (obs-rust/obs-studio#7799).
 *
 * Negative margins give Qt the missing space, so it lays the window out only
 * once. A second layout after Qt's own would never end: each of the two
 * changes the docks, and every change asks for a new layout. */
inline void LayoutAtMinimum(QMainWindow *window)
{
	class Filter : public QObject {
	public:
		explicit Filter(QMainWindow *window) : QObject(window), window(window)
		{
			window->installEventFilter(this);
		}

		bool eventFilter(QObject *, QEvent *event) override
		{
			const QEvent::Type type = event->type();
			if (!busy && (type == QEvent::Resize || type == QEvent::LayoutRequest)) {
				busy = true; /* New margins send a resize event. */
				Update();
				busy = false;
			}
			return false;
		}

	private:
		void Update()
		{
			/* The hint contains the margins set here. */
			const QSize minimum = window->minimumSizeHint().shrunkBy(window->contentsMargins());
			const QSize missing = (minimum - window->size()).expandedTo(QSize(0, 0));
			/* Qt raises negative margins to those of the safe area
			 * (a notch), which is 0 or more. */
			window->setAttribute(Qt::WA_ContentsMarginsRespectsSafeArea, missing.isNull());
			window->setContentsMargins(0, 0, -missing.width(), -missing.height());
		}

		QMainWindow *window;
		bool busy = false;
	};
	new Filter(window);
}
