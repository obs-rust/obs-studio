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
#include <QList>
#include <QPointer>
#include <QWidget>
#include <QWindow>

#include <utility>

/* Keeps the window of a native child widget where the widget is.
 *
 * Qt moves that window when the widget itself moves, but not when only a
 * container around it does: the widget keeps its place in the container and
 * gets no event. The window, on Wayland a surface of its own, then stays
 * behind on top of other widgets, and old pixels show where it should be
 * (#7665). So this watches every container up to the native parent. */
class NativeChildPosition : public QObject {
	QWidget *widget;
	QList<QPointer<QWidget>> watched;

	void Watch()
	{
		for (const QPointer<QWidget> &old : std::as_const(watched)) {
			if (old) {
				old->removeEventFilter(this);
			}
		}
		watched.clear();
		for (QWidget *w = widget; w; w = w->isWindow() ? nullptr : w->parentWidget()) {
			w->installEventFilter(this);
			watched.append(w);
		}
	}

	void Sync()
	{
		QWidget *native = widget->isWindow() ? nullptr : widget->nativeParentWidget();
		QWindow *window = widget->windowHandle();
		if (!native || !window) {
			return;
		}
		const QPoint position = widget->mapTo(native, QPoint(0, 0));
		if (window->position() != position) {
			window->setPosition(position);
		}
	}

public:
	explicit NativeChildPosition(QWidget *widget_) : QObject(widget_), widget(widget_) { Watch(); }

protected:
	bool eventFilter(QObject *object, QEvent *event) override
	{
		if (event->type() == QEvent::ParentChange) {
			Watch();
		} else if (event->type() == QEvent::Move && object != widget) {
			Sync();
		}
		return QObject::eventFilter(object, event);
	}
};
